//! Media Foundation itself: its functions, found when first used, and what reading and writing
//! share.
//!
//! Its libraries are loaded by [`library`] and never linked. Windows N editions do not have them,
//! and a program that is linked to a missing library does not start.

use std::ffi::{OsString, c_void};
use std::fmt;
use std::mem::transmute;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::sync::OnceLock;

use windows::Win32::Foundation::HMODULE;
use windows::Win32::Media::MediaFoundation::{
    IMFAttributes, IMFByteStream, IMFMediaBuffer, IMFMediaSource, IMFMediaType, IMFPluginControl,
    IMFPluginControl2, IMFSample, IMFSinkWriter, IMFSourceReader, IMFSourceResolver, IMFTransform,
    MF_E_INVALIDINDEX, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
    MF_PLUGIN_CONTROL_POLICY_USE_APPROVED_PLUGINS, MF_VERSION, MFMediaType_Audio,
    MFSTARTUP_NOSOCKET,
};
use windows::Win32::System::Com::{CoIncrementMTAUsage, IStream};
use windows::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    GetModuleFileNameW, GetModuleHandleExW, GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32,
    LoadLibraryExW,
};
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows::core::{GUID, HRESULT, Interface, PCSTR, PCWSTR, s, w};

/// A failed Windows call: what was being done, and what Windows said.
#[derive(Debug, Clone)]
pub(crate) struct Failure {
    /// What failed.
    call: &'static str,
    /// Windows' own error, or the reason given here.
    reason: String,
}

impl Failure {
    /// A failure of `call` that Windows did not report itself.
    pub(super) fn new(call: &'static str, reason: impl Into<String>) -> Self {
        Failure {
            call,
            reason: reason.into(),
        }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} failed: {}", self.call, self.reason)
    }
}

impl std::error::Error for Failure {}

/// Names the call behind a Windows error.
pub(super) trait Context<T> {
    /// This result, with its error as the [`Failure`] of `call`.
    fn during(self, call: &'static str) -> Result<T, Failure>;
}

impl<T> Context<T> for windows::core::Result<T> {
    fn during(self, call: &'static str) -> Result<T, Failure> {
        self.map_err(|e| {
            let code = e.code().0 as u32;
            Failure::new(call, format!("{} ({code:#010X})", e.message().trim()))
        })
    }
}

/// A function's address, before its signature is known.
type Address = unsafe extern "system" fn() -> isize;
/// A function that makes a COM object. The last argument of this and the rest is where to put it.
type Make = unsafe extern "system" fn(*mut *mut c_void) -> HRESULT;
/// One given the number of items to make room for.
type MakeSized = unsafe extern "system" fn(*mut *mut c_void, u32) -> HRESULT;
/// One given a length in bytes.
type MakeBuffer = unsafe extern "system" fn(u32, *mut *mut c_void) -> HRESULT;
/// One given another object.
type MakeFromOne = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT;
/// One given two other objects, the second of which may be null.
type MakeFromTwo = unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT;
/// One given a URL, which may be null, and two other objects.
type MakeAtUrl =
    unsafe extern "system" fn(PCWSTR, *mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT;
/// `MFStartup`, given the version and flags.
type Startup = unsafe extern "system" fn(u32, u32) -> HRESULT;

/// The Media Foundation functions used, from its two libraries.
pub(super) struct Api {
    create_attributes: MakeSized,
    create_media_type: Make,
    create_memory_buffer: MakeBuffer,
    create_sample: Make,
    create_source_resolver: Make,
    get_plugin_control: Make,
    byte_stream_on_stream: MakeFromOne,
    source_reader: MakeFromTwo,
    sink_writer: MakeAtUrl,
}

/// Loads the system library `name`, from the system folder only.
fn library(name: PCWSTR) -> Result<HMODULE, Failure> {
    // SAFETY: `name` is a constant, zero-ended string. Only the system folder is searched,
    // so the library is Windows' own, and running its start-up code is as safe as if it were
    // linked.
    unsafe { LoadLibraryExW(name, None, LOAD_LIBRARY_SEARCH_SYSTEM32) }
        .during("loading Media Foundation")
}

/// The address of `name` in `library`.
fn function(library: HMODULE, name: PCSTR) -> Result<Address, Failure> {
    // SAFETY: `library` is loaded, and is never freed; `name` is a constant, zero-ended string.
    unsafe { GetProcAddress(library, name) }
        .ok_or_else(|| Failure::new("finding a Media Foundation function", "it is missing"))
}

/// Makes a COM object with `make`, which is given where to put it.
fn created<T: Interface>(
    call: &'static str,
    make: impl FnOnce(*mut *mut c_void) -> HRESULT,
) -> Result<T, Failure> {
    let mut raw = std::ptr::null_mut();
    make(&mut raw).ok().during(call)?;
    if raw.is_null() {
        return Err(Failure::new(call, "it made nothing"));
    }
    // SAFETY: every caller passes a function documented to store one owned reference to a `T` when
    // it succeeds, and it did.
    Ok(unsafe { T::from_raw(raw) })
}

impl Api {
    /// Loads Media Foundation, starts it without its network code, and limits it to approved
    /// components. It stays loaded and started until the process ends.
    fn start() -> Result<Api, Failure> {
        let platform = library(w!("mfplat.dll"))?;
        let read_write = library(w!("mfreadwrite.dll"))?;
        /// The function `$name` of `$library`, as a `$signature`.
        macro_rules! find {
            ($library:expr, $name:literal, $signature:ty) => {{
                let address = function($library, s!($name))?;
                // SAFETY: `address` is that of the function named, and `$signature` is its
                // documented signature, with interface pointers as `*mut c_void`.
                unsafe { transmute::<Address, $signature>(address) }
            }};
        }
        let api = Api {
            create_attributes: find!(platform, "MFCreateAttributes", MakeSized),
            create_media_type: find!(platform, "MFCreateMediaType", Make),
            create_memory_buffer: find!(platform, "MFCreateMemoryBuffer", MakeBuffer),
            create_sample: find!(platform, "MFCreateSample", Make),
            create_source_resolver: find!(platform, "MFCreateSourceResolver", Make),
            get_plugin_control: find!(platform, "MFGetPluginControl", Make),
            byte_stream_on_stream: find!(platform, "MFCreateMFByteStreamOnStream", MakeFromOne),
            source_reader: find!(
                read_write,
                "MFCreateSourceReaderFromMediaSource",
                MakeFromTwo
            ),
            sink_writer: find!(read_write, "MFCreateSinkWriterFromURL", MakeAtUrl),
        };
        let startup = find!(platform, "MFStartup", Startup);
        // SAFETY: no requirement beyond the signature. The cookie is dropped, so the process keeps
        // its multi-threaded apartment, which threads that never joined one (and Media
        // Foundation's own) use.
        unsafe { CoIncrementMTAUsage() }.during("CoIncrementMTAUsage")?;
        // SAFETY: the version is the one these bindings describe; no pointer is passed.
        unsafe { startup(MF_VERSION, MFSTARTUP_NOSOCKET) }
            .ok()
            .during("MFStartup")?;
        let control: IMFPluginControl = created("MFGetPluginControl", |out| {
            // SAFETY: `out` is a valid place for the pointer.
            unsafe { (api.get_plugin_control)(out) }
        })?;
        let control: IMFPluginControl2 = control.cast().during("IMFPluginControl2")?;
        // SAFETY: the object is live; no pointer is passed.
        unsafe { control.SetPolicy(MF_PLUGIN_CONTROL_POLICY_USE_APPROVED_PLUGINS) }
            .during("IMFPluginControl2::SetPolicy")?;
        Ok(api)
    }

    /// Media Foundation, started on the first call; the failure to, every time, if it is missing.
    pub(super) fn get() -> Result<&'static Api, Failure> {
        static API: OnceLock<Result<Api, Failure>> = OnceLock::new();
        API.get_or_init(Api::start).as_ref().map_err(Clone::clone)
    }

    /// An empty set of attributes.
    pub(super) fn attributes(&self) -> Result<IMFAttributes, Failure> {
        created("MFCreateAttributes", |out| {
            // SAFETY: `out` is a valid place for the pointer.
            unsafe { (self.create_attributes)(out, 4) }
        })
    }

    /// An audio media type of `subtype`, with nothing else set.
    pub(super) fn audio_type(&self, subtype: &GUID) -> Result<IMFMediaType, Failure> {
        let media_type: IMFMediaType = created("MFCreateMediaType", |out| {
            // SAFETY: `out` is a valid place for the pointer.
            unsafe { (self.create_media_type)(out) }
        })?;
        set_guid(&media_type, &MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        set_guid(&media_type, &MF_MT_SUBTYPE, subtype)?;
        Ok(media_type)
    }

    /// `stream` as Media Foundation's own kind of stream.
    pub(super) fn byte_stream(&self, stream: &IStream) -> Result<IMFByteStream, Failure> {
        created("MFCreateMFByteStreamOnStream", |out| {
            // SAFETY: `stream` is live, and the byte stream takes its own reference to it; `out`
            // is a valid place for the pointer.
            unsafe { (self.byte_stream_on_stream)(stream.as_raw(), out) }
        })
    }

    /// A reader of `source`.
    pub(super) fn source_reader(
        &self,
        source: &IMFMediaSource,
    ) -> Result<IMFSourceReader, Failure> {
        created("MFCreateSourceReaderFromMediaSource", |out| {
            // SAFETY: `source` is live, and the reader takes its own reference to it; attributes
            // are optional; `out` is a valid place for the pointer.
            unsafe { (self.source_reader)(source.as_raw(), std::ptr::null_mut(), out) }
        })
    }

    /// A writer to `stream`, set up by `attributes`.
    pub(super) fn sink_writer(
        &self,
        stream: &IMFByteStream,
        attributes: &IMFAttributes,
    ) -> Result<IMFSinkWriter, Failure> {
        created("MFCreateSinkWriterFromURL", |out| {
            // SAFETY: the URL is optional when there is a stream; both objects are live, and the
            // writer takes its own references; `out` is a valid place for the pointer.
            unsafe { (self.sink_writer)(PCWSTR::null(), stream.as_raw(), attributes.as_raw(), out) }
        })
    }

    /// The object that finds the parser for a stream.
    pub(super) fn source_resolver(&self) -> Result<IMFSourceResolver, Failure> {
        created("MFCreateSourceResolver", |out| {
            // SAFETY: `out` is a valid place for the pointer.
            unsafe { (self.create_source_resolver)(out) }
        })
    }

    /// A sample holding a copy of `bytes`, at `time` for `duration`, both in 100 ns units.
    pub(super) fn sample(
        &self,
        bytes: &[u8],
        time: i64,
        duration: i64,
    ) -> Result<IMFSample, Failure> {
        let length = u32::try_from(bytes.len())
            .map_err(|_| Failure::new("MFCreateMemoryBuffer", "the block is too long"))?;
        let buffer: IMFMediaBuffer = created("MFCreateMemoryBuffer", |out| {
            // SAFETY: `out` is a valid place for the pointer.
            unsafe { (self.create_memory_buffer)(length, out) }
        })?;
        let mut data = std::ptr::null_mut();
        let mut room = 0;
        // SAFETY: the out-pointers are valid for the call. The buffer is this function's alone.
        unsafe { buffer.Lock(&mut data, Some(&mut room), None) }.during("IMFMediaBuffer::Lock")?;
        if data.is_null() || room < length {
            return Err(Failure::new("IMFMediaBuffer::Lock", "the buffer is short"));
        }
        // SAFETY: `data` points to `room` writable bytes, at least `bytes.len()`, until `Unlock`,
        // in memory no one else has yet.
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), data, bytes.len()) };
        // SAFETY: the buffer was locked above, and `data` is not used after this.
        unsafe { buffer.Unlock() }.during("IMFMediaBuffer::Unlock")?;
        // SAFETY: `length` bytes were written above, and the buffer holds at least that many.
        unsafe { buffer.SetCurrentLength(length) }.during("IMFMediaBuffer::SetCurrentLength")?;
        let sample: IMFSample = created("MFCreateSample", |out| {
            // SAFETY: `out` is a valid place for the pointer.
            unsafe { (self.create_sample)(out) }
        })?;
        // SAFETY: both objects are live; the sample takes its own reference to the buffer.
        unsafe { sample.AddBuffer(&buffer) }.during("IMFSample::AddBuffer")?;
        // SAFETY: the sample is live; no pointer is passed.
        unsafe { sample.SetSampleTime(time) }.during("IMFSample::SetSampleTime")?;
        // SAFETY: as above.
        unsafe { sample.SetSampleDuration(duration) }.during("IMFSample::SetSampleDuration")?;
        Ok(sample)
    }
}

/// Whether Media Foundation is there and started, starting it if need be.
pub(crate) fn available() -> Result<(), Failure> {
    Api::get().map(|_| ())
}

/// Sets the GUID `key` of `attributes` to `value`.
pub(super) fn set_guid(
    attributes: &IMFAttributes,
    key: &GUID,
    value: &GUID,
) -> Result<(), Failure> {
    // SAFETY: both GUIDs outlive the call, which copies them.
    unsafe { attributes.SetGUID(key, value) }.during("IMFAttributes::SetGUID")
}

/// Sets the number `key` of `attributes` to `value`.
pub(super) fn set_u32(attributes: &IMFAttributes, key: &GUID, value: u32) -> Result<(), Failure> {
    // SAFETY: the GUID outlives the call, which copies it.
    unsafe { attributes.SetUINT32(key, value) }.during("IMFAttributes::SetUINT32")
}

/// The GUID `key` of `attributes`.
pub(super) fn guid(attributes: &IMFAttributes, key: &GUID) -> Result<GUID, Failure> {
    // SAFETY: the GUID outlives the call.
    unsafe { attributes.GetGUID(key) }.during("IMFAttributes::GetGUID")
}

/// The number `key` of `attributes`.
pub(super) fn u32_of(attributes: &IMFAttributes, key: &GUID) -> Result<u32, Failure> {
    // SAFETY: the GUID outlives the call.
    unsafe { attributes.GetUINT32(key) }.during("IMFAttributes::GetUINT32")
}

/// The file name, in lower case, of the library in the system folder that holds `object`'s code.
///
/// # Errors
///
/// If that library is anywhere else.
pub(super) fn system_library_of(object: &impl Interface) -> Result<String, Failure> {
    const CALL: &str = "checking whose codec this is";
    // SAFETY: a COM object starts with a pointer to its method table, which is in the library that
    // implements it. It is read, and not followed.
    let table = unsafe { *object.as_raw().cast::<*const u16>() };
    let mut module = HMODULE::default();
    let flags =
        GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
    // SAFETY: with these flags the "name" is an address to look up, which need not be a string, and
    // `module` is a valid place for the handle. The handle is used only while `object` keeps its
    // library loaded.
    unsafe { GetModuleHandleExW(flags, PCWSTR(table), &mut module) }.during(CALL)?;
    let mut name = [0u16; 1024];
    // SAFETY: the module is loaded; the buffer's length is passed with it.
    let length = unsafe { GetModuleFileNameW(Some(module), &mut name) } as usize;
    let mut folder = [0u16; 1024];
    // SAFETY: the buffer's length is passed with it.
    let folder_length = unsafe { GetSystemDirectoryW(Some(&mut folder)) } as usize;
    let path = |text: &[u16], length: usize| {
        // A length of 0 is a failure; one of the buffer's length or more, a name cut short.
        text.get(..length)
            .filter(|t| !t.is_empty() && t.len() < text.len())
            .map(|t| PathBuf::from(OsString::from_wide(t)))
            .ok_or_else(|| Failure::new(CALL, "Windows does not say"))
    };
    let library = path(&name, length)?;
    let system = path(&folder, folder_length)?;
    let in_system = library
        .parent()
        .is_some_and(|p| p.as_os_str().eq_ignore_ascii_case(system.as_os_str()));
    match library.file_name() {
        Some(file) if in_system => Ok(file.to_string_lossy().to_ascii_lowercase()),
        _ => Err(Failure::new(
            CALL,
            format!("{} is not part of Windows", library.display()),
        )),
    }
}

/// Checks that each of a stream's `transforms` is one of the Windows `libraries`.
///
/// # Errors
///
/// For any that is not, or if there are none.
pub(super) fn check_transforms(
    libraries: &[&str],
    transform: impl Fn(u32, *mut Option<IMFTransform>) -> windows::core::Result<()>,
) -> Result<(), Failure> {
    const CALL: &str = "checking whose codec this is";
    /// More than a stream can need: a codec and a converter or two.
    const MOST: u32 = 8;
    for index in 0..MOST {
        let mut found = None;
        match transform(index, &mut found) {
            Err(e) if e.code() == MF_E_INVALIDINDEX && index > 0 => return Ok(()),
            result => result.during(CALL)?,
        }
        let found = found.ok_or_else(|| Failure::new(CALL, "there is none"))?;
        let library = system_library_of(&found)?;
        if !libraries.contains(&library.as_str()) {
            return Err(Failure::new(CALL, format!("{library} is not expected")));
        }
    }
    Err(Failure::new(CALL, "there are too many"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sys::FileStream;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    /// An object whose code is in this program, as a third party's would be in its library.
    fn not_windows_own() -> std::io::Result<IStream> {
        let program = std::fs::File::open(std::env::current_exe()?)?;
        Ok(FileStream::reading(program).to_com())
    }

    #[test]
    fn test_system_library_of_refuses_code_from_elsewhere() -> TestResult {
        let refused = system_library_of(&not_windows_own()?);
        assert!(
            matches!(&refused, Err(e) if e.to_string().contains("not part of Windows")),
            "{refused:?}"
        );
        let Ok(api) = Api::get() else {
            eprintln!("SKIPPED in part: this Windows has no Media Foundation");
            return Ok(());
        };
        assert_eq!(system_library_of(&api.attributes()?)?, "mfplat.dll");
        Ok(())
    }

    #[test]
    fn test_codecs_work_on_a_windows_thread() -> TestResult {
        use crate::WindowsCodecs;
        use platform_interfaces::{Codecs, EncodeSettings, FlacDepth};
        use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
        if available().is_err() {
            eprintln!("SKIPPED: this Windows has no Media Foundation");
            return Ok(());
        }
        let path = std::env::temp_dir().join(format!("debussy-sta-{}.flac", std::process::id()));
        let decode = || -> Result<usize, platform_interfaces::Error> {
            // SAFETY: no requirement beyond the signature. This thread ends soon, and with it its
            // apartment.
            let joined = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            assert!(joined.is_ok());
            let settings = EncodeSettings::Flac {
                depth: FlacDepth::Int16,
            };
            let mut encoder = WindowsCodecs::new().encode(&path, settings, 48_000, 1)?;
            encoder.write(&[0.25; 20_000])?;
            encoder.finish()?;
            let mut decoder = WindowsCodecs::new().decode(&path)?;
            let (mut frames, mut block) = (0, vec![0.0; 1000]);
            loop {
                match decoder.read(&mut block)? {
                    0 => return Ok(frames),
                    n => frames += n,
                }
            }
        };
        // A thread with windows has a single-threaded apartment, as the file dialogs need.
        let frames = std::thread::scope(|s| s.spawn(decode).join());
        assert_eq!(frames.map_err(|_| "the thread panicked")??, 20_000);
        std::fs::remove_file(&path)?;
        Ok(())
    }

    #[test]
    fn test_check_transforms_wants_only_the_libraries_named() {
        // No transform at all is refused, as are an unexpected end and an empty answer.
        let end = || windows::core::Error::from(MF_E_INVALIDINDEX);
        assert!(check_transforms(&["a.dll"], |_, _| Err(end())).is_err());
        assert!(check_transforms(&["a.dll"], |_, _| Ok(())).is_err());
    }
}
