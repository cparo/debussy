//! [`SourceReader`]: decodes one compressed stream through Media Foundation's source reader, with
//! only the parser for its format and only Windows' own decoder for it.

use windows::Win32::Media::MediaFoundation::{
    IMFMediaSource, IMFSourceReader, IMFSourceReaderEx, MF_BYTESTREAM_CONTENT_TYPE,
    MF_E_INVALIDSTREAMNUMBER, MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_BLOCK_ALIGNMENT,
    MF_MT_AUDIO_NUM_CHANNELS, MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
    MF_RESOLUTION_DISABLE_LOCAL_PLUGINS, MF_RESOLUTION_MEDIASOURCE,
    MF_RESOLUTION_PLUGIN_CONTROL_POLICY_APPROVED_ONLY, MF_SOURCE_READER_ALL_STREAMS,
    MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED, MF_SOURCE_READERF_ENDOFSTREAM,
    MF_SOURCE_READERF_ERROR, MFAudioFormat_AAC, MFAudioFormat_FLAC, MFAudioFormat_Float,
    MFAudioFormat_MP3, MFAudioFormat_PCM, MFMediaType_Audio, MFMediaType_Video,
};
use windows::core::{HSTRING, Interface, PCWSTR};

use platform_interfaces::CodecFormat;

use super::failure::{Context, Failure};
use super::file_stream::FileStream;
use super::media_foundation::{Api, check_transforms, guid, system_library_of, u32_of};

/// The most streams looked at in one file.
const MAX_STREAMS: u32 = 64;

/// Windows' own decoders' libraries.
const DECODERS: [&str; 3] = ["msauddecmft.dll", "mp3dmod.dll", "msflacdecoder.dll"];

/// How decoded samples are laid out: whole interleaved frames of little-endian numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PcmFormat {
    /// Frames per second.
    pub(crate) sample_rate: u32,
    /// Channels per frame.
    pub(crate) channels: u32,
    /// Bits per sample: 32 if `float`.
    pub(crate) bits: u32,
    /// Whether samples are floating point, not signed integers.
    pub(crate) float: bool,
}

/// A decoder of the one audio stream of a file.
pub(crate) struct SourceReader {
    reader: IMFSourceReader,
    stream: u32,
    format: PcmFormat,
}

// SAFETY: the source reader, like all Media Foundation's objects, is free-threaded: it may be
// called from any thread, without marshalling. This type owns it and is not `Sync`, so calls on it
// never overlap. The stream below it, `FileStream`, is `Send` and `Sync`.
unsafe impl Send for SourceReader {}

impl SourceReader {
    /// Opens `file`, which holds `format` in a container of the MIME type `mime`.
    pub(crate) fn open(
        file: &FileStream,
        format: CodecFormat,
        mime: &str,
    ) -> Result<Self, Failure> {
        let api = Api::get()?;
        let bytes = api.byte_stream(&file.to_com())?;
        let attributes: windows::Win32::Media::MediaFoundation::IMFAttributes =
            bytes.cast().during("IMFByteStream attributes")?;
        // SAFETY: the GUID and the string outlive the call, which copies both.
        unsafe { attributes.SetString(&MF_BYTESTREAM_CONTENT_TYPE, &HSTRING::from(mime)) }
            .during("IMFAttributes::SetString")?;
        // Only parsers for this MIME type, as the flag that lets others try is not set.
        let flags = MF_RESOLUTION_MEDIASOURCE.0
            | MF_RESOLUTION_DISABLE_LOCAL_PLUGINS.0
            | MF_RESOLUTION_PLUGIN_CONTROL_POLICY_APPROVED_ONLY.0;
        let (mut kind, mut source) = (Default::default(), None);
        // SAFETY: the stream is live; the URL and the properties are optional; the out-pointers are
        // valid for the call.
        unsafe {
            api.source_resolver()?.CreateObjectFromByteStream(
                &bytes,
                PCWSTR::null(),
                flags as u32,
                None,
                &mut kind,
                &mut source,
            )
        }
        .during("IMFSourceResolver::CreateObjectFromByteStream")?;
        let source: IMFMediaSource = source
            .ok_or_else(|| Failure::new("IMFSourceResolver", "it made nothing"))?
            .cast()
            .during("IMFMediaSource")?;
        // The reader shuts its source down when it goes. Without one, that has to be done here, or
        // the source never lets go of the file.
        let reader = system_library_of(&source)
            .and_then(|_| api.source_reader(&source))
            .inspect_err(|_| {
                // SAFETY: the source is live, and nothing else uses it. The file is refused, so
                // a failure to shut down changes nothing.
                let _ = unsafe { source.Shutdown() };
            })?;
        let stream = only_audio_stream(&reader, format)?;
        // SAFETY: the reader is live; no pointer is passed.
        unsafe { reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false) }
            .during("IMFSourceReader::SetStreamSelection")?;
        // SAFETY: as above.
        unsafe { reader.SetStreamSelection(stream, true) }
            .during("IMFSourceReader::SetStreamSelection")?;
        choose_output(api, &reader, stream, format)?;
        let ex: IMFSourceReaderEx = reader.cast().during("IMFSourceReaderEx")?;
        check_transforms(&DECODERS, |index, out| {
            // SAFETY: `out` is a valid place for the transform; the category is optional.
            unsafe { ex.GetTransformForStream(stream, index, None, out) }
        })?;
        let format = current_format(&reader, stream)?;
        Ok(SourceReader {
            reader,
            stream,
            format,
        })
    }

    /// The layout of the samples last read, or of the first before any are.
    pub(crate) fn format(&self) -> PcmFormat {
        self.format
    }

    /// Appends the next decoded bytes to `out`. `false` at the end.
    pub(crate) fn read(&mut self, out: &mut Vec<u8>) -> Result<bool, Failure> {
        const CALL: &str = "IMFSourceReader::ReadSample";
        let (mut flags, mut time, mut sample) = (0, 0, None);
        // SAFETY: the reader is live and in its synchronous mode, as it has no callback; the
        // out-pointers are valid for the call; the stream's index is not asked for.
        unsafe {
            self.reader.ReadSample(
                self.stream,
                0,
                None,
                Some(&mut flags),
                Some(&mut time),
                Some(&mut sample),
            )
        }
        .during(CALL)?;
        if flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
            return Err(Failure::new(CALL, "the stream is broken"));
        }
        if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
            self.format = current_format(&self.reader, self.stream)?;
        }
        if let Some(sample) = sample {
            // SAFETY: the sample is live.
            let buffer = unsafe { sample.ConvertToContiguousBuffer() }
                .during("IMFSample::ConvertToContiguousBuffer")?;
            let (mut data, mut length) = (std::ptr::null_mut(), 0);
            // SAFETY: the out-pointers are valid for the call.
            unsafe { buffer.Lock(&mut data, None, Some(&mut length)) }
                .during("IMFMediaBuffer::Lock")?;
            if !data.is_null() {
                // SAFETY: `data` points to `length` initialised bytes until `Unlock`, and they are
                // copied here before it.
                out.extend_from_slice(unsafe { std::slice::from_raw_parts(data, length as usize) });
            }
            // SAFETY: the buffer was locked above, and `data` is not used after this.
            unsafe { buffer.Unlock() }.during("IMFMediaBuffer::Unlock")?;
        }
        Ok(flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 == 0)
    }
}

/// The index of the file's one audio stream, which must hold `format`; a file with video, or with
/// more audio, is refused.
fn only_audio_stream(reader: &IMFSourceReader, format: CodecFormat) -> Result<u32, Failure> {
    const CALL: &str = "choosing the audio stream";
    let expected = match format {
        CodecFormat::Mp3 => MFAudioFormat_MP3,
        CodecFormat::Aac => MFAudioFormat_AAC,
        CodecFormat::Flac => MFAudioFormat_FLAC,
    };
    let mut audio = None;
    for stream in 0..MAX_STREAMS {
        // SAFETY: the reader is live; no pointer is passed.
        let native = match unsafe { reader.GetNativeMediaType(stream, 0) } {
            Ok(native) => native,
            Err(e) if e.code() == MF_E_INVALIDSTREAMNUMBER => {
                return audio.ok_or_else(|| Failure::new(CALL, "there is none"));
            }
            Err(e) => return Err(e).during("IMFSourceReader::GetNativeMediaType"),
        };
        let major = guid(&native, &MF_MT_MAJOR_TYPE)?;
        if major == MFMediaType_Video {
            return Err(Failure::new(CALL, "the file has video"));
        }
        if major != MFMediaType_Audio {
            continue;
        }
        if guid(&native, &MF_MT_SUBTYPE)? != expected {
            return Err(Failure::new(CALL, "it is not MP3, AAC or FLAC"));
        }
        if audio.replace(stream).is_some() {
            return Err(Failure::new(CALL, "there are several"));
        }
    }
    Err(Failure::new(CALL, "the file has too many streams"))
}

/// Has `stream` decoded to what Windows' decoder for `format` makes itself: integers of the file's
/// own depth from FLAC, and floating point from the rest. Asked for anything else, the reader puts
/// a converter after the decoder.
fn choose_output(
    api: &Api,
    reader: &IMFSourceReader,
    stream: u32,
    format: CodecFormat,
) -> Result<(), Failure> {
    let wanted = api.audio_type(match format {
        CodecFormat::Flac => &MFAudioFormat_PCM,
        CodecFormat::Mp3 | CodecFormat::Aac => &MFAudioFormat_Float,
    })?;
    // SAFETY: the reader and the type are live; the reserved argument must be null.
    unsafe { reader.SetCurrentMediaType(stream, None, &wanted) }
        .during("IMFSourceReader::SetCurrentMediaType")
}

/// The layout `stream` is decoded to now.
fn current_format(reader: &IMFSourceReader, stream: u32) -> Result<PcmFormat, Failure> {
    const CALL: &str = "IMFSourceReader::GetCurrentMediaType";
    // SAFETY: the reader is live; no pointer is passed.
    let current = unsafe { reader.GetCurrentMediaType(stream) }.during(CALL)?;
    let subtype = guid(&current, &MF_MT_SUBTYPE)?;
    let float = subtype == MFAudioFormat_Float;
    let format = PcmFormat {
        sample_rate: u32_of(&current, &MF_MT_AUDIO_SAMPLES_PER_SECOND)?,
        channels: u32_of(&current, &MF_MT_AUDIO_NUM_CHANNELS)?,
        bits: u32_of(&current, &MF_MT_AUDIO_BITS_PER_SAMPLE)?,
        float,
    };
    let known = if float {
        format.bits == 32
    } else {
        subtype == MFAudioFormat_PCM && matches!(format.bits, 16 | 24 | 32)
    };
    let frame = format.channels.checked_mul(format.bits / 8);
    if !known || frame != Some(u32_of(&current, &MF_MT_AUDIO_BLOCK_ALIGNMENT)?) {
        return Err(Failure::new(CALL, format!("unknown samples: {format:?}")));
    }
    Ok(format)
}
