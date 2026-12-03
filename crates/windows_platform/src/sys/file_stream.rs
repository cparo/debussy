//! [`FileStream`]: an open file as the COM stream Media Foundation reads and writes. Media
//! Foundation never sees a path or a URL, so it can open nothing but the file that was checked.

use std::ffi::c_void;
use std::fs::File;
use std::io::{self, ErrorKind, Read, Seek, SeekFrom, Write};
use std::sync::atomic::{AtomicU32, Ordering, fence};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use windows::Win32::Foundation::{
    E_NOINTERFACE, E_NOTIMPL, E_POINTER, S_FALSE, S_OK, STG_E_ACCESSDENIED, STG_E_INVALIDFUNCTION,
    STG_E_INVALIDPOINTER, STG_E_READFAULT, STG_E_WRITEFAULT,
};
use windows::Win32::System::Com::{
    ISequentialStream, ISequentialStream_Vtbl, IStream, IStream_Vtbl, STATSTG, STGM_READ,
    STGM_READWRITE, STGTY_STREAM, STREAM_SEEK, STREAM_SEEK_CUR, STREAM_SEEK_END, STREAM_SEEK_SET,
};
use windows::core::{GUID, HRESULT, IUnknown, IUnknown_Vtbl, Interface};

/// A file shared with Media Foundation, which may use it from its own threads. Dropping this closes
/// the file, though Media Foundation may keep its streams for longer: they fail from then on.
#[derive(Debug)]
pub(crate) struct FileStream(Arc<Stream>);

/// What [`FileStream`] and its COM streams share.
#[derive(Debug)]
struct Stream {
    shared: Mutex<Shared>,
    writable: bool,
}

#[derive(Debug)]
struct Shared {
    /// `None` once closed.
    file: Option<File>,
    /// The first error of the file itself, which Media Foundation reports less plainly.
    error: Option<io::Error>,
}

impl FileStream {
    /// `file`, open for reading, to be read only.
    pub(crate) fn reading(file: File) -> Self {
        FileStream::new(file, false)
    }

    /// `file`, open for reading and writing, to be read and written.
    pub(crate) fn writing(file: File) -> Self {
        FileStream::new(file, true)
    }

    fn new(file: File, writable: bool) -> Self {
        let shared = Mutex::new(Shared {
            file: Some(file),
            error: None,
        });
        FileStream(Arc::new(Stream { shared, writable }))
    }

    /// Runs `f` on the file, which nothing else uses meanwhile.
    pub(crate) fn with_file<T, E: From<io::Error>>(
        &self,
        f: impl FnOnce(&mut File) -> Result<T, E>,
    ) -> Result<T, E> {
        f(self.0.lock().file()?)
    }

    /// The first error reading or writing the file met, once.
    pub(crate) fn take_error(&self) -> Option<io::Error> {
        self.0.lock().error.take()
    }

    /// The COM stream over the same file.
    pub(super) fn to_com(&self) -> IStream {
        let stream = Box::new(ComStream {
            methods: &METHODS,
            references: AtomicU32::new(1),
            file: Arc::clone(&self.0),
        });
        // SAFETY: the object starts with a pointer to `IStream`'s methods, as its interface pointer
        // must, and the one reference it counts is the one given away here.
        unsafe { IStream::from_raw(Box::into_raw(stream).cast()) }
    }
}

impl Drop for FileStream {
    fn drop(&mut self) {
        self.0.lock().file = None;
    }
}

impl Stream {
    fn lock(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Shared {
    /// The file, unless it is closed.
    fn file(&mut self) -> io::Result<&mut File> {
        self.file
            .as_mut()
            .ok_or_else(|| io::Error::other("the file is closed"))
    }
}

/// Reads until `bytes` is full or the file ends.
fn fill(file: &mut File, bytes: &mut [u8]) -> io::Result<usize> {
    let mut done = 0;
    while let Some(rest) = bytes.get_mut(done..).filter(|r| !r.is_empty()) {
        match file.read(rest) {
            Ok(0) => break,
            Ok(n) => done += n,
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(done)
}

/// The COM object: `IStream` by hand, as the `windows` crate's macro for writing one needs a
/// dependency of its own. It is made in a `Box` and freed by the last `Release`.
#[repr(C)]
struct ComStream {
    /// First, where COM looks for it.
    methods: &'static IStream_Vtbl,
    references: AtomicU32,
    file: Arc<Stream>,
}

static METHODS: IStream_Vtbl = IStream_Vtbl {
    base__: ISequentialStream_Vtbl {
        base__: IUnknown_Vtbl {
            QueryInterface: query_interface,
            AddRef: add_ref,
            Release: release,
        },
        Read: read,
        Write: write,
    },
    Seek: seek,
    SetSize: set_size,
    CopyTo: copy_to,
    Commit: commit,
    Revert: revert,
    LockRegion: lock_region,
    UnlockRegion: lock_region,
    Stat: stat,
    Clone: clone,
};

/// The file behind `this`.
///
/// # Safety
///
/// `this` must be the pointer COM passed to one of [`METHODS`], used only until that returns.
unsafe fn file<'a>(this: *mut c_void) -> &'a Stream {
    // SAFETY: COM passes the pointer the object was made with, and its caller holds a reference,
    // so the object lives until the method returns. It is only ever shared: `Stream` is `Sync`.
    unsafe { &(*this.cast::<ComStream>()).file }
}

unsafe extern "system" fn query_interface(
    this: *mut c_void,
    iid: *const GUID,
    interface: *mut *mut c_void,
) -> HRESULT {
    /// `IAgileObject`: callable from any thread. It has `IUnknown`'s methods only.
    const AGILE: GUID = GUID::from_u128(0x94ea2b94_e9cc_49e0_c0ff_ee64ca8f5b90);
    if iid.is_null() || interface.is_null() {
        return E_POINTER;
    }
    // SAFETY: the caller passes a valid interface id, and `interface` as a place for a pointer.
    unsafe {
        if [IUnknown::IID, ISequentialStream::IID, IStream::IID, AGILE].contains(&*iid) {
            // Each of these interfaces' methods are the first of `METHODS`.
            add_ref(this);
            interface.write(this);
            S_OK
        } else {
            interface.write(std::ptr::null_mut());
            E_NOINTERFACE
        }
    }
}

unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
    // SAFETY: as in `file`.
    let references = unsafe { &(*this.cast::<ComStream>()).references };
    references.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "system" fn release(this: *mut c_void) -> u32 {
    // SAFETY: as in `file`. The borrow ends before the object is freed.
    let left = unsafe { &(*this.cast::<ComStream>()).references }.fetch_sub(1, Ordering::Release);
    if left == 1 {
        // Everything the other references did is seen before the object goes.
        fence(Ordering::Acquire);
        // SAFETY: this was the last reference, so nothing uses the object now or later, and it was
        // made by `Box::into_raw` in `to_com`.
        drop(unsafe { Box::from_raw(this.cast::<ComStream>()) });
    }
    left - 1
}

unsafe extern "system" fn read(
    this: *mut c_void,
    to: *mut c_void,
    length: u32,
    read: *mut u32,
) -> HRESULT {
    if to.is_null() {
        return STG_E_INVALIDPOINTER;
    }
    // SAFETY: the caller passes `length` writable bytes at `to`, this call's alone. They are set
    // before they are seen as a slice, so they are initialised.
    let bytes = unsafe {
        to.cast::<u8>().write_bytes(0, length as usize);
        std::slice::from_raw_parts_mut(to.cast::<u8>(), length as usize)
    };
    // SAFETY: `this` is COM's.
    let mut shared = unsafe { file(this) }.lock();
    let (done, result) = match shared.file().and_then(|f| fill(f, bytes)) {
        Ok(n) if n == bytes.len() => (n, S_OK),
        Ok(n) => (n, S_FALSE),
        Err(e) => {
            shared.error.get_or_insert(e);
            (0, STG_E_READFAULT)
        }
    };
    if !read.is_null() {
        // SAFETY: the caller passes null or a valid place for the count.
        unsafe { read.write(done as u32) };
    }
    result
}

unsafe extern "system" fn write(
    this: *mut c_void,
    from: *const c_void,
    length: u32,
    written: *mut u32,
) -> HRESULT {
    // SAFETY: `this` is COM's.
    let file = unsafe { file(this) };
    if !file.writable {
        return STG_E_ACCESSDENIED;
    }
    if from.is_null() {
        return STG_E_INVALIDPOINTER;
    }
    // SAFETY: the caller passes `length` readable bytes at `from`, unchanged during the call.
    let bytes = unsafe { std::slice::from_raw_parts(from.cast::<u8>(), length as usize) };
    let mut shared = file.lock();
    let (done, result) = match shared.file().and_then(|f| f.write_all(bytes)) {
        Ok(()) => (length, S_OK),
        Err(e) => {
            shared.error.get_or_insert(e);
            (0, STG_E_WRITEFAULT)
        }
    };
    if !written.is_null() {
        // SAFETY: the caller passes null or a valid place for the count.
        unsafe { written.write(done) };
    }
    result
}

unsafe extern "system" fn seek(
    this: *mut c_void,
    offset: i64,
    origin: STREAM_SEEK,
    position: *mut u64,
) -> HRESULT {
    let to = match origin {
        // The offset from the start is an unsigned number in a signed argument.
        STREAM_SEEK_SET => SeekFrom::Start(offset as u64),
        STREAM_SEEK_CUR => SeekFrom::Current(offset),
        STREAM_SEEK_END => SeekFrom::End(offset),
        _ => return STG_E_INVALIDFUNCTION,
    };
    // SAFETY: `this` is COM's.
    let file = unsafe { file(this) };
    // A seek to before the start is the caller's mistake, not a fault of the file.
    let Ok(now) = file.lock().file().and_then(|f| f.seek(to)) else {
        return STG_E_INVALIDFUNCTION;
    };
    if !position.is_null() {
        // SAFETY: the caller passes null or a valid place for the position.
        unsafe { position.write(now) };
    }
    S_OK
}

unsafe extern "system" fn set_size(this: *mut c_void, size: u64) -> HRESULT {
    // SAFETY: `this` is COM's.
    let file = unsafe { file(this) };
    if !file.writable {
        return STG_E_ACCESSDENIED;
    }
    let mut shared = file.lock();
    if let Err(e) = shared.file().and_then(|f| f.set_len(size)) {
        shared.error.get_or_insert(e);
        return STG_E_WRITEFAULT;
    }
    S_OK
}

unsafe extern "system" fn copy_to(
    _: *mut c_void,
    _: *mut c_void,
    _: u64,
    _: *mut u64,
    _: *mut u64,
) -> HRESULT {
    E_NOTIMPL
}

/// Every write has already reached the file.
unsafe extern "system" fn commit(_: *mut c_void, _: u32) -> HRESULT {
    S_OK
}

unsafe extern "system" fn revert(_: *mut c_void) -> HRESULT {
    E_NOTIMPL
}

/// Locking and unlocking part of the file, which a stream need not offer.
unsafe extern "system" fn lock_region(_: *mut c_void, _: u64, _: u64, _: u32) -> HRESULT {
    STG_E_INVALIDFUNCTION
}

unsafe extern "system" fn stat(this: *mut c_void, answer: *mut STATSTG, _: u32) -> HRESULT {
    if answer.is_null() {
        return STG_E_INVALIDPOINTER;
    }
    // SAFETY: `this` is COM's.
    let file = unsafe { file(this) };
    let Ok(metadata) = file.lock().file().and_then(|f| f.metadata()) else {
        return STG_E_READFAULT;
    };
    let stat = STATSTG {
        r#type: STGTY_STREAM.0 as u32,
        cbSize: metadata.len(),
        grfMode: if file.writable {
            STGM_READWRITE
        } else {
            STGM_READ
        },
        ..Default::default()
    };
    // SAFETY: the caller passes a valid place for the answer. The stream has no name, so the caller
    // has nothing to free.
    unsafe { answer.write(stat) };
    S_OK
}

/// A second stream would need a position of its own.
unsafe extern "system" fn clone(_: *mut c_void, copy: *mut *mut c_void) -> HRESULT {
    if !copy.is_null() {
        // SAFETY: the caller passes null or a valid place for a pointer.
        unsafe { copy.write(std::ptr::null_mut()) };
    }
    E_NOTIMPL
}

#[cfg(test)]
mod tests {
    use windows::Win32::System::Com::STATFLAG;

    use super::*;

    fn temp(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("debussy-stream-{}-{name}", std::process::id()))
    }

    #[test]
    fn test_com_stream_counts_its_references() -> Result<(), Box<dyn std::error::Error>> {
        let path = temp("count");
        std::fs::write(&path, b"")?;
        let stream = FileStream::reading(File::open(&path)?);
        let com = stream.to_com();
        assert_eq!(Arc::strong_count(&stream.0), 2);
        let base: ISequentialStream = com.cast()?;
        assert!(com.cast::<windows::Win32::System::Com::IPersist>().is_err());
        drop(com);
        assert_eq!(Arc::strong_count(&stream.0), 2);
        drop(base);
        assert_eq!(Arc::strong_count(&stream.0), 1);
        drop(stream);
        std::fs::remove_file(&path)?;
        Ok(())
    }

    #[test]
    fn test_reading_stream_reads_and_refuses_writes() -> Result<(), Box<dyn std::error::Error>> {
        let path = temp("read");
        std::fs::write(&path, b"0123456789")?;
        let stream = FileStream::reading(File::open(&path)?);
        let com = stream.to_com();
        let mut stat = STATSTG::default();
        let (mut bytes, mut read, mut position) = ([0u8; 8], 0, 0);
        // SAFETY: every pointer is to a local of the size passed.
        unsafe {
            com.Stat(&mut stat, STATFLAG(0))?;
            com.Seek(4, STREAM_SEEK_SET, Some(&mut position))?;
            let result = com.Read(bytes.as_mut_ptr().cast(), 8, Some(&mut read));
            // Fewer bytes than asked for are a success that says so.
            assert_eq!(result, S_FALSE);
            assert!(com.Seek(-1, STREAM_SEEK_SET, None).is_err());
            assert!(com.Write(bytes.as_ptr().cast(), 1, None).is_err());
            assert!(com.SetSize(0).is_err());
        }
        assert_eq!((stat.cbSize, position, read), (10, 4, 6));
        assert_eq!(&bytes, b"456789\0\0");
        drop((com, stream));
        assert_eq!(std::fs::read(&path)?, b"0123456789");
        std::fs::remove_file(&path)?;
        Ok(())
    }

    #[test]
    fn test_dropping_the_stream_closes_the_file() -> Result<(), Box<dyn std::error::Error>> {
        use std::os::windows::fs::OpenOptionsExt;
        let path = temp("close");
        std::fs::write(&path, b"0123456789")?;
        // Shared for reading only.
        let file = File::options().read(true).share_mode(1).open(&path)?;
        let stream = FileStream::reading(file);
        let com = stream.to_com();
        assert!(File::options().write(true).open(&path).is_err());
        drop(stream);
        // Though Media Foundation may still hold `com`, which then fails.
        File::options().write(true).open(&path)?;
        let mut bytes = [0u8; 4];
        // SAFETY: the pointer is to a local of the size passed.
        let result = unsafe { com.Read(bytes.as_mut_ptr().cast(), 4, None) };
        assert_eq!(result, STG_E_READFAULT);
        // SAFETY: no pointer is passed.
        assert!(unsafe { com.Seek(0, STREAM_SEEK_SET, None) }.is_err());
        std::fs::remove_file(&path)?;
        Ok(())
    }

    #[test]
    fn test_stream_keeps_the_files_own_error() -> Result<(), Box<dyn std::error::Error>> {
        let path = temp("write");
        std::fs::write(&path, b"")?;
        // Open for reading only, so writing fails in the file.
        let stream = FileStream::writing(File::open(&path)?);
        let com = stream.to_com();
        // SAFETY: the pointer is to one readable byte.
        let result = unsafe { com.Write(b"x".as_ptr().cast(), 1, None) };
        assert_eq!(result, STG_E_WRITEFAULT);
        assert!(stream.take_error().is_some() && stream.take_error().is_none());
        drop((com, stream));
        std::fs::remove_file(&path)?;
        Ok(())
    }
}
