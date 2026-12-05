//! [`Converter`]: one channel's whole signal at another sample rate, in step with the original.

use dsp::{Quality, Resampler};

use crate::error::Error;

/// Frames converted at a time.
const CHUNK: usize = 16_384;

/// The frames `frames` at `from` hertz come to at `to`: the same duration, rounded up.
pub(crate) fn converted_frames(frames: u64, from: u32, to: u32) -> u64 {
    (u128::from(frames) * u128::from(to)).div_ceil(u128::from(from)) as u64
}

/// Converts one channel with the import-quality resampler, removing its delay to the nearest
/// sample.
pub(crate) struct Converter {
    resampler: Resampler,
    from: u32,
    to: u32,
    /// Output frames still to drop to undo the resampler's delay.
    skip: usize,
    /// Frames taken in and given out.
    taken: u64,
    given: u64,
    converted: Vec<f32>,
}

impl Converter {
    /// A converter from `from` hertz to `to`.
    ///
    /// # Errors
    ///
    /// [`Error::Resample`] if the ratio is too complex.
    pub(crate) fn new(from: u32, to: u32) -> Result<Self, Error> {
        let resampler = Resampler::new(from, to, Quality::Import)
            .map_err(|source| Error::Resample { from, to, source })?;
        Ok(Converter {
            skip: resampler.latency().round() as usize,
            resampler,
            from,
            to,
            taken: 0,
            given: 0,
            converted: vec![0.0; CHUNK * (to as usize / from.max(1) as usize + 2)],
        })
    }

    /// Converts `input`, giving `out` what is ready.
    pub(crate) fn push(
        &mut self,
        input: &[f32],
        out: &mut impl FnMut(&[f32]) -> Result<(), Error>,
    ) -> Result<(), Error> {
        self.taken += input.len() as u64;
        self.convert(input, u64::MAX, out)
    }

    /// Gives `out` the rest, so that it has had exactly [`converted_frames`] of the input.
    pub(crate) fn finish(
        &mut self,
        out: &mut impl FnMut(&[f32]) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let frames = converted_frames(self.taken, self.from, self.to);
        let silence = vec![0.0f32; CHUNK];
        while self.given < frames {
            self.convert(&silence, frames, out)?;
        }
        Ok(())
    }

    /// Converts `input`, giving `out` up to `limit` frames in total.
    fn convert(
        &mut self,
        input: &[f32],
        limit: u64,
        out: &mut impl FnMut(&[f32]) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let mut consumed = 0;
        while consumed < input.len() {
            let (used, produced) = self
                .resampler
                .process(&input[consumed..], &mut self.converted);
            consumed += used;
            let dropped = self.skip.min(produced);
            self.skip -= dropped;
            let ready = &self.converted[dropped..produced];
            let n = (ready.len() as u64).min(limit.saturating_sub(self.given)) as usize;
            if n > 0 {
                out(&ready[..n])?;
                self.given += n as u64;
            }
            if used == 0 && produced == 0 {
                break;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_converter_keeps_length_and_position() -> Result<(), Box<dyn std::error::Error>> {
        let (from, to) = (96_000, 48_000);
        let wave = |n: usize, rate: u32| {
            (std::f64::consts::TAU * 1000.0 * n as f64 / f64::from(rate)).sin() as f32
        };
        let input: Vec<f32> = (0..9_601).map(|n| wave(n, from)).collect();
        let mut converter = Converter::new(from, to)?;
        let mut output = Vec::new();
        let mut keep = |ready: &[f32]| {
            output.extend_from_slice(ready);
            Ok(())
        };
        for chunk in input.chunks(77) {
            converter.push(chunk, &mut keep)?;
        }
        converter.finish(&mut keep)?;
        assert_eq!(output.len(), 4_801);
        assert_eq!(converted_frames(9_601, from, to), 4_801);
        // Half a frame of the delay can be left over: 0.07 at 1 kHz.
        for (n, sample) in output.iter().enumerate().take(4_000).skip(800) {
            assert!((sample - wave(n, to)).abs() < 0.07, "frame {n}: {sample}");
        }
        Ok(())
    }
}
