//! [`CurvePlayer`]: plays a [`BakedEnvelope`] for one voice, with sustain and glide
//! (`docs/architecture/modulation.md` "Instrument curves", ADR-0182).

use crate::baked::BakedEnvelope;

/// Where a [`CurvePlayer`] is in its envelope.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Stage {
    /// At rest at the envelope's end: before its first gate, or after it played through.
    #[default]
    Idle,
    /// Playing the part up to the sustain anchor, or a one-shot envelope, after a gate-on.
    Attack,
    /// Holding at the sustain anchor while the gate is on.
    Hold,
    /// Playing the part after the sustain anchor, after the gate went off.
    Release,
}

/// Plays an envelope for one voice. It holds no table: every call takes the
/// [`BakedEnvelope`] to read, so the table may be replaced between calls and the player goes on
/// from its place in time. Never allocates.
///
/// A gate-on plays from 0; with a sustain anchor the envelope holds there until a gate-off, then
/// plays from the sustain anchor to the end. Without one it plays to the end and ignores
/// gate-off. A part never starts with a jump: it starts with an offset of the level it left
/// minus its own start value, which fades linearly to 0 over its glide time (see
/// [`BakedEnvelope::attack_glide`]).
#[derive(Debug, Clone, PartialEq)]
pub struct CurvePlayer {
    stage: Stage,
    /// Where it is in the envelope, in seconds.
    position: f64,
    /// The table line last read.
    cursor: usize,
    level: f32,
    /// The offset when the current glide started.
    offset: f32,
    /// The glide's length and what is left of it, in seconds of envelope time.
    glide_length: f64,
    glide_left: f64,
    /// Envelope seconds per sample: the rate scale over the sample rate.
    step: f64,
    sample_rate: f64,
    scale: f64,
}

impl Default for CurvePlayer {
    fn default() -> Self {
        Self::new()
    }
}

impl CurvePlayer {
    /// An idle player at level 0 with a rate scale of 1, at 48 kHz.
    pub fn new() -> Self {
        CurvePlayer {
            stage: Stage::Idle,
            position: 0.0,
            cursor: 0,
            level: 0.0,
            offset: 0.0,
            glide_length: 0.0,
            glide_left: 0.0,
            step: 1.0 / 48_000.0,
            sample_rate: 48_000.0,
            scale: 1.0,
        }
    }

    /// Sets the sample rate; one that is not positive and finite is 1.
    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.sample_rate = if sample_rate.is_finite() && sample_rate > 0.0 {
            f64::from(sample_rate)
        } else {
            1.0
        };
        self.step = self.scale / self.sample_rate;
    }

    /// Sets how many times as fast as drawn the envelope plays (keyboard rate scaling); clamped
    /// to 1/64–64, NaN is 1. Takes effect at the next sample.
    pub fn set_rate_scale(&mut self, scale: f32) {
        self.scale = if scale.is_nan() {
            1.0
        } else {
            f64::from(scale.clamp(1.0 / 64.0, 64.0))
        };
        self.step = self.scale / self.sample_rate;
    }

    /// Opens the gate: plays `table` from 0, gliding from the current level.
    pub fn gate_on(&mut self, table: &BakedEnvelope) {
        self.stage = Stage::Attack;
        self.start_part(0.0, table.start_value(), table.attack_glide());
    }

    /// Closes the gate: plays `table` from its sustain anchor, gliding from the current level.
    /// Does nothing when idle, when releasing, or when `table` has no sustain anchor.
    pub fn gate_off(&mut self, table: &BakedEnvelope) {
        let Some(sustain) = table.sustain() else {
            return;
        };
        if matches!(self.stage, Stage::Attack | Stage::Hold) {
            self.stage = Stage::Release;
            let start = table.value_from(&mut self.cursor, sustain);
            self.start_part(sustain, start, table.release_glide());
        }
    }

    /// Rests at the end of `table` at once, with no glide.
    pub fn reset(&mut self, table: &BakedEnvelope) {
        self.stage = Stage::Idle;
        self.position = table.end();
        self.level = table.end_value();
        self.offset = 0.0;
        self.glide_left = 0.0;
    }

    /// Starts a part at `position`, whose value there is `start`, with an offset that fades over
    /// `glide` seconds.
    fn start_part(&mut self, position: f64, start: f32, glide: f64) {
        self.position = position;
        let offset = self.level - start;
        self.offset = if offset.is_finite() { offset } else { 0.0 };
        self.glide_length = glide;
        self.glide_left = glide;
    }

    /// Advances one sample through `table` and returns the new level.
    pub fn next_value(&mut self, table: &BakedEnvelope) -> f32 {
        let end = table.end();
        match self.stage {
            Stage::Idle => self.position = end,
            Stage::Attack => {
                self.position += self.step;
                match table.sustain() {
                    Some(sustain) if self.position >= sustain => {
                        self.position = sustain;
                        self.stage = Stage::Hold;
                    }
                    _ if self.position >= end => {
                        self.position = end;
                        self.stage = Stage::Idle;
                    }
                    _ => {}
                }
            }
            Stage::Hold => match table.sustain() {
                Some(sustain) => self.position = sustain,
                // The table changed to a one-shot one: play on.
                None => self.stage = Stage::Attack,
            },
            Stage::Release => {
                self.position += self.step;
                if self.position >= end {
                    self.position = end;
                    self.stage = Stage::Idle;
                }
            }
        }
        self.glide_left = (self.glide_left - self.step).max(0.0);
        let fade = if self.glide_length > 0.0 {
            (self.glide_left / self.glide_length) as f32
        } else {
            0.0
        };
        self.level = table.value_from(&mut self.cursor, self.position) + self.offset * fade;
        self.level
    }

    /// The level given for the latest sample.
    pub fn level(&self) -> f32 {
        self.level
    }

    /// The stage.
    pub fn stage(&self) -> Stage {
        self.stage
    }

    /// Where it is in the envelope, in seconds.
    pub fn position(&self) -> f64 {
        self.position
    }

    /// Whether it is at rest with no glide left.
    pub fn is_idle(&self) -> bool {
        self.stage == Stage::Idle && self.glide_left <= 0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::InstrumentCurveError;
    use crate::instrument_curve::{Anchor, EnvelopeCurve, ValueRange};

    const RATE: f32 = 1_000.0;
    const DB: ValueRange = ValueRange::new(-96.0, 0.0);

    /// −96 dB, up to 0 dB at 0.1 s, down to −20 dB at 0.3 s (sustain), down to −96 dB at 0.5 s;
    /// straight lines.
    fn adsr(sustain: Option<usize>) -> Result<BakedEnvelope, InstrumentCurveError> {
        let curve = EnvelopeCurve::new(
            vec![
                Anchor::new(0.0, -96.0),
                Anchor::new(0.1, 0.0),
                Anchor::new(0.3, -20.0),
                Anchor::new(0.5, -96.0),
            ],
            sustain,
            DB,
        )?;
        Ok(BakedEnvelope::new(&curve))
    }

    fn player(table: &BakedEnvelope) -> CurvePlayer {
        let mut player = CurvePlayer::new();
        player.set_sample_rate(RATE);
        player.reset(table);
        player
    }

    /// Runs `samples` samples and returns the levels.
    fn run(player: &mut CurvePlayer, table: &BakedEnvelope, samples: usize) -> Vec<f32> {
        (0..samples).map(|_| player.next_value(table)).collect()
    }

    fn largest_step(levels: &[f32]) -> f32 {
        levels
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max)
    }

    #[test]
    fn test_next_value_holds_at_sustain_until_gate_off() -> Result<(), InstrumentCurveError> {
        let table = adsr(Some(2))?;
        let mut p = player(&table);
        p.gate_on(&table);
        let levels = run(&mut p, &table, 1_000);
        assert!((levels[99] - 0.0).abs() < 1e-3, "peak {}", levels[99]);
        assert_eq!(p.stage(), Stage::Hold);
        assert!((levels[999] + 20.0).abs() < 1e-4);
        p.gate_off(&table);
        assert_eq!(p.stage(), Stage::Release);
        let release = run(&mut p, &table, 250);
        assert!((release[99] + 58.0).abs() < 0.5, "{}", release[99]);
        assert!(p.is_idle());
        assert_eq!(p.level(), -96.0);
        Ok(())
    }

    #[test]
    fn test_next_value_one_shot_ignores_gate_off() -> Result<(), InstrumentCurveError> {
        let table = adsr(None)?;
        let mut p = player(&table);
        p.gate_on(&table);
        run(&mut p, &table, 50);
        p.gate_off(&table);
        assert_eq!(p.stage(), Stage::Attack);
        let rest = run(&mut p, &table, 460);
        assert!(p.is_idle());
        assert!(
            (rest[249] + 20.0).abs() < 0.5,
            "passes the would-be sustain"
        );
        Ok(())
    }

    #[test]
    fn test_gate_off_before_sustain_glides() -> Result<(), InstrumentCurveError> {
        let table = adsr(Some(2))?;
        let mut p = player(&table);
        p.gate_on(&table);
        let attack = run(&mut p, &table, 50);
        let before = p.level();
        assert!((before + 48.0).abs() < 1.0, "{before}");
        p.gate_off(&table);
        let release = run(&mut p, &table, 250);
        // No jump: from about −48 dB, not from the sustain's −20 dB.
        assert!((release[0] - before).abs() < 1.0, "{}", release[0]);
        // Never faster than the steeper of the release line and the offset's fade.
        let mut all = attack;
        all.extend(&release);
        assert!(largest_step(&all) < 1.0, "{}", largest_step(&all));
        assert!(p.is_idle());
        assert_eq!(p.level(), -96.0);
        Ok(())
    }

    #[test]
    fn test_gate_on_during_release_glides() -> Result<(), InstrumentCurveError> {
        let table = adsr(Some(2))?;
        let mut p = player(&table);
        p.gate_on(&table);
        run(&mut p, &table, 400);
        p.gate_off(&table);
        run(&mut p, &table, 50);
        let before = p.level();
        p.gate_on(&table);
        let again = run(&mut p, &table, 200);
        assert!((again[0] - before).abs() < 1.0, "{} vs {before}", again[0]);
        assert!(largest_step(&again) < 1.5, "{}", largest_step(&again));
        // The offset is gone by the end of the first segment.
        assert!(again[99].abs() < 1e-3, "{}", again[99]);
        Ok(())
    }

    #[test]
    fn test_set_rate_scale_runs_faster() -> Result<(), InstrumentCurveError> {
        let table = adsr(None)?;
        let mut p = player(&table);
        p.set_rate_scale(2.0);
        p.gate_on(&table);
        let levels = run(&mut p, &table, 260);
        assert!(levels[49].abs() < 1e-3, "peak at half the time");
        assert!(p.is_idle());
        p.set_rate_scale(f32::NAN);
        p.gate_on(&table);
        let levels = run(&mut p, &table, 100);
        assert!(levels[99].abs() < 1e-3);
        Ok(())
    }

    #[test]
    fn test_next_value_follows_a_replaced_table() -> Result<(), InstrumentCurveError> {
        let held = adsr(Some(2))?;
        let one_shot = adsr(None)?;
        let mut p = player(&held);
        p.gate_on(&held);
        run(&mut p, &held, 400);
        assert_eq!(p.stage(), Stage::Hold);
        // The sustain anchor is removed while held: it plays on.
        run(&mut p, &one_shot, 300);
        assert!(p.is_idle());
        Ok(())
    }

    #[test]
    fn test_sustain_at_start_and_end() -> Result<(), InstrumentCurveError> {
        let at_start = adsr(Some(0))?;
        let mut p = player(&at_start);
        p.gate_on(&at_start);
        run(&mut p, &at_start, 10);
        assert_eq!(p.stage(), Stage::Hold);
        assert!(p.level() < -90.0);
        let at_end = adsr(Some(3))?;
        let mut p = player(&at_end);
        p.gate_on(&at_end);
        run(&mut p, &at_end, 600);
        p.gate_off(&at_end);
        run(&mut p, &at_end, 5);
        assert!(p.is_idle());
        Ok(())
    }

    #[test]
    fn test_nan_guards() -> Result<(), InstrumentCurveError> {
        let table = adsr(Some(2))?;
        let mut p = player(&table);
        p.set_sample_rate(f32::NAN);
        p.set_sample_rate(RATE);
        p.level = f32::NAN;
        p.gate_on(&table);
        assert!(run(&mut p, &table, 100).iter().all(|v| v.is_finite()));
        Ok(())
    }
}
