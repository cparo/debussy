//! [`SinkWriter`]: encodes one stream of samples through Media Foundation's sink writer, with
//! Windows' own encoders.

use windows::Win32::Media::MediaFoundation::{
    IMFSinkWriter, IMFSinkWriterEx, MF_MT_AUDIO_AVG_BYTES_PER_SECOND, MF_MT_AUDIO_BITS_PER_SAMPLE,
    MF_MT_AUDIO_BLOCK_ALIGNMENT, MF_MT_AUDIO_NUM_CHANNELS, MF_MT_AUDIO_SAMPLES_PER_SECOND,
    MF_TRANSCODE_CONTAINERTYPE, MFAudioFormat_AAC, MFAudioFormat_FLAC, MFAudioFormat_PCM,
    MFTranscodeContainerType_FLAC, MFTranscodeContainerType_MPEG4,
};
use windows::core::Interface;

use super::failure::{Context, Failure};
use super::file_stream::FileStream;
use super::media_foundation::{Api, check_transforms, set_guid, set_u32};

/// Windows' own encoders' libraries.
const ENCODERS: [&str; 2] = ["mfaacenc.dll", "msflacencoder.dll"];

/// 100 ns units, in which Media Foundation counts time, per second.
const TICKS: u64 = 10_000_000;

/// What to encode to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Target {
    /// AAC-LC in an MPEG-4 file.
    Aac {
        /// Bytes per second.
        bytes_per_second: u32,
    },
    /// FLAC in its own file.
    Flac,
}

/// An encoder of interleaved little-endian integer samples into one file.
pub(crate) struct SinkWriter {
    api: &'static Api,
    writer: IMFSinkWriter,
    stream: u32,
    sample_rate: u64,
    /// Bytes per frame.
    frame: usize,
    /// Frames written.
    frames: u64,
}

// SAFETY: the sink writer, like all Media Foundation's objects, is free-threaded: it may be called
// from any thread, without marshalling. This type owns it and is not `Sync`, so calls on it never
// overlap. The stream below it, `FileStream`, is `Send` and `Sync`.
unsafe impl Send for SinkWriter {}

impl SinkWriter {
    /// Starts writing `target` to `file`, from samples of `bits` bits.
    pub(crate) fn create(
        file: &FileStream,
        target: Target,
        sample_rate: u32,
        channels: u16,
        bits: u32,
    ) -> Result<Self, Failure> {
        const CALL: &str = "setting up the encoder";
        let frame = u32::from(channels) * bits / 8;
        if frame == 0 || sample_rate == 0 {
            return Err(Failure::new(CALL, "the format has no samples"));
        }
        let api = Api::get()?;
        let (container, subtype) = match target {
            Target::Aac { .. } => (MFTranscodeContainerType_MPEG4, MFAudioFormat_AAC),
            Target::Flac => (MFTranscodeContainerType_FLAC, MFAudioFormat_FLAC),
        };
        let attributes = api.attributes()?;
        set_guid(&attributes, &MF_TRANSCODE_CONTAINERTYPE, &container)?;
        let bytes = api.byte_stream(&file.to_com())?;
        let writer = api.sink_writer(&bytes, &attributes)?;

        let typed = |subtype| {
            let media_type = api.audio_type(subtype)?;
            set_u32(&media_type, &MF_MT_AUDIO_SAMPLES_PER_SECOND, sample_rate)?;
            set_u32(&media_type, &MF_MT_AUDIO_NUM_CHANNELS, channels.into())?;
            set_u32(&media_type, &MF_MT_AUDIO_BITS_PER_SAMPLE, bits)?;
            Ok::<_, Failure>(media_type)
        };
        let output = typed(&subtype)?;
        if let Target::Aac { bytes_per_second } = target {
            set_u32(&output, &MF_MT_AUDIO_AVG_BYTES_PER_SECOND, bytes_per_second)?;
        }
        // SAFETY: the writer and the type are live.
        let stream = unsafe { writer.AddStream(&output) }.during("IMFSinkWriter::AddStream")?;
        let input = typed(&MFAudioFormat_PCM)?;
        set_u32(&input, &MF_MT_AUDIO_BLOCK_ALIGNMENT, frame)?;
        set_u32(
            &input,
            &MF_MT_AUDIO_AVG_BYTES_PER_SECOND,
            frame.saturating_mul(sample_rate),
        )?;
        // SAFETY: the writer and the type are live; encoding parameters are optional.
        unsafe { writer.SetInputMediaType(stream, &input, None) }
            .during("IMFSinkWriter::SetInputMediaType")?;
        let ex: IMFSinkWriterEx = writer.cast().during("IMFSinkWriterEx")?;
        check_transforms(&ENCODERS, |index, out| {
            // SAFETY: `out` is a valid place for the transform; the category is optional.
            unsafe { ex.GetTransformForStream(stream, index, None, out) }
        })?;
        // SAFETY: the writer is live and its stream is set up.
        unsafe { writer.BeginWriting() }.during("IMFSinkWriter::BeginWriting")?;
        Ok(SinkWriter {
            api,
            writer,
            stream,
            sample_rate: sample_rate.into(),
            frame: frame as usize,
            frames: 0,
        })
    }

    /// The time of `frame`, in 100 ns units.
    fn time(&self, frame: u64) -> i64 {
        let time = u128::from(frame) * u128::from(TICKS) / u128::from(self.sample_rate);
        i64::try_from(time).unwrap_or(i64::MAX)
    }

    /// Encodes the whole frames in `bytes`.
    pub(crate) fn write(&mut self, bytes: &[u8]) -> Result<(), Failure> {
        let frames = bytes.len() / self.frame;
        if frames == 0 {
            return Ok(());
        }
        let end = self.frames + frames as u64;
        let (from, to) = (self.time(self.frames), self.time(end));
        let sample = self
            .api
            .sample(&bytes[..frames * self.frame], from, to - from)?;
        // SAFETY: the writer is live and has begun writing; it takes its own reference to the
        // sample.
        unsafe { self.writer.WriteSample(self.stream, &sample) }
            .during("IMFSinkWriter::WriteSample")?;
        self.frames = end;
        Ok(())
    }

    /// Encodes what is left and completes the file.
    pub(crate) fn finish(self) -> Result<(), Failure> {
        // SAFETY: the writer is live, and is not used after this.
        unsafe { self.writer.Finalize() }.during("IMFSinkWriter::Finalize")
    }
}
