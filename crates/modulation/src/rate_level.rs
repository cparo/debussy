//! [`RateLevel`]: a four-segment envelope of times and levels, each segment a straight line in
//! its own unit that takes its set time whatever distance it covers
//! (`docs/architecture/instruments.md` "FM synthesizer", ADR-0177).

/// How fast a held envelope follows a change of its hold level, in units per second: a change
/// made while holding is slewed, not jumped.
const HOLD_SLEW_PER_SECOND: f32 = 9_600.0;

/// Where a [`RateLevel`] is in its cycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Stage {
    /// At rest: before its first gate, or after its release reached level 4.
    #[default]
    Idle,
    /// Running segment 1, 2 or 3 (0, 1 or 2 here) towards that level, after a gate-on.
    Attack(u8),
    /// Holding at level 3 while the gate is on.
    Hold,
    /// Running to level 4 after the gate went off.
    Release,
}

/// A rate/level envelope: on a gate-on it runs from wherever it is to level 1 over time 1, then
/// to level 2 over time 2, then to level 3 over time 3, and holds there; on a gate-off it runs to
/// level 4 over time 4 and rests. Each segment is a straight line in the levels' own unit (dB for
/// an amplitude envelope, so exponential in amplitude; semitones for a pitch envelope) and takes
/// its time, divided by the rate scale, whatever distance it covers. Never allocates.
#[derive(Debug, Clone, PartialEq)]
pub struct RateLevel {
    stage: Stage,
    level: f32,
    /// The current segment's target.
    target: f32,
    /// The change per sample in the current segment.
    step: f32,
    /// Samples left in the current segment.
    remaining: u32,
    /// Levels 1 to 4.
    levels: [f32; 4],
    /// Times 1 to 4, in seconds.
    times: [f32; 4],
    /// The factor every time is divided by.
    scale: f32,
    sample_rate: f32,
}

impl Default for RateLevel {
    fn default() -> Self {
        Self::new()
    }
}

impl RateLevel {
    /// An idle envelope at level 0 with every level 0, every time 0 and a rate scale of 1, at
    /// 48 kHz.
    pub fn new() -> Self {
        RateLevel {
            stage: Stage::Idle,
            level: 0.0,
            target: 0.0,
            step: 0.0,
            remaining: 0,
            levels: [0.0; 4],
            times: [0.0; 4],
            scale: 1.0,
            sample_rate: 48_000.0,
        }
    }

    /// Sets times 1 to 4 in seconds (0 or less, or NaN, is one sample) and levels 1 to 4, at
    /// `sample_rate`. A segment already running keeps its course; the new values take effect
    /// from the next segment, and a held envelope slews to the new level 3.
    pub fn set(&mut self, times: [f32; 4], levels: [f32; 4], sample_rate: f32) {
        self.times = times.map(|t| if t.is_nan() { 0.0 } else { t.max(0.0) });
        self.levels = levels.map(|l| if l.is_nan() { 0.0 } else { l });
        self.sample_rate = if sample_rate.is_finite() && sample_rate > 0.0 {
            sample_rate
        } else {
            1.0
        };
    }

    /// Sets the factor every time is divided by (keyboard rate scaling); clamped to 1/64–64, NaN
    /// is 1. Takes effect from the next segment.
    pub fn set_rate_scale(&mut self, scale: f32) {
        self.scale = if scale.is_nan() {
            1.0
        } else {
            scale.clamp(1.0 / 64.0, 64.0)
        };
    }

    /// Opens the gate: runs from the current level to level 1.
    pub fn gate_on(&mut self) {
        self.begin(Stage::Attack(0));
    }

    /// Closes the gate: runs from the current level to level 4. Does nothing while idle.
    pub fn gate_off(&mut self) {
        if self.stage != Stage::Idle {
            self.begin(Stage::Release);
        }
    }

    /// Rests at level 4 at once.
    pub fn reset(&mut self) {
        self.stage = Stage::Idle;
        self.level = self.levels[3];
        self.remaining = 0;
    }

    /// Starts the segment of `stage` from the current level.
    fn begin(&mut self, stage: Stage) {
        let index = match stage {
            Stage::Attack(n) => usize::from(n.min(2)),
            Stage::Release => 3,
            Stage::Idle | Stage::Hold => {
                self.stage = stage;
                return;
            }
        };
        let samples = (self.times[index] / self.scale * self.sample_rate)
            .round()
            .clamp(1.0, 1.0e9);
        // At most 1e9, within `u32`.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let remaining = samples as u32;
        self.stage = stage;
        self.target = self.levels[index];
        self.remaining = remaining;
        self.step = (self.target - self.level) / samples;
    }

    /// Advances one sample and returns the new level.
    pub fn next_value(&mut self) -> f32 {
        match self.stage {
            Stage::Idle => {}
            Stage::Hold => {
                let slew = HOLD_SLEW_PER_SECOND / self.sample_rate;
                let delta = (self.levels[2] - self.level).clamp(-slew, slew);
                self.level += delta;
            }
            Stage::Attack(_) | Stage::Release => {
                self.remaining = self.remaining.saturating_sub(1);
                if self.remaining == 0 {
                    self.level = self.target;
                    match self.stage {
                        Stage::Attack(n) if n < 2 => self.begin(Stage::Attack(n + 1)),
                        Stage::Attack(_) => self.stage = Stage::Hold,
                        _ => self.stage = Stage::Idle,
                    }
                } else {
                    self.level += self.step;
                }
            }
        }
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

    /// Whether the envelope is at rest.
    pub fn is_idle(&self) -> bool {
        self.stage == Stage::Idle
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 48_000.0;

    fn envelope(times: [f32; 4], levels: [f32; 4]) -> RateLevel {
        let mut env = RateLevel::new();
        env.set(times, levels, RATE);
        env.reset();
        env
    }

    /// Samples until `env` leaves `stage`, at most `limit`.
    fn samples_in(env: &mut RateLevel, stage: Stage, limit: usize) -> usize {
        (0..limit)
            .take_while(|_| {
                env.next_value();
                env.stage() == stage
            })
            .count()
            + 1
    }

    #[test]
    fn test_rate_level_each_segment_takes_its_time() {
        let mut env = envelope([0.01, 0.02, 0.1, 0.05], [0.0, -20.0, -40.0, -96.0]);
        assert_eq!(env.level(), -96.0);
        env.gate_on();
        assert_eq!(samples_in(&mut env, Stage::Attack(0), 100_000), 480);
        assert_eq!(env.level(), 0.0);
        assert_eq!(samples_in(&mut env, Stage::Attack(1), 100_000), 960);
        assert_eq!(env.level(), -20.0);
        assert_eq!(samples_in(&mut env, Stage::Attack(2), 100_000), 4_800);
        assert_eq!(env.level(), -40.0);
        assert_eq!(env.stage(), Stage::Hold);
        for _ in 0..1_000 {
            assert_eq!(env.next_value(), -40.0);
        }
        env.gate_off();
        assert_eq!(samples_in(&mut env, Stage::Release, 100_000), 2_400);
        assert_eq!(env.level(), -96.0);
        assert!(env.is_idle());
    }

    #[test]
    fn test_rate_level_segment_is_a_straight_line_whatever_the_distance() {
        let mut env = envelope([0.01, 1.0, 1.0, 1.0], [-48.0, -48.0, -48.0, -96.0]);
        env.gate_on();
        let first = env.next_value();
        let second = env.next_value();
        assert!(((second - first) - 0.1).abs() < 1e-4, "{first} {second}");
        // The same time over half the distance halves the step.
        let mut short = envelope([0.01, 1.0, 1.0, 1.0], [-72.0, -72.0, -72.0, -96.0]);
        short.gate_on();
        let step = short.next_value() - (-96.0);
        assert!((step - 0.05).abs() < 1e-4, "{step}");
    }

    #[test]
    fn test_rate_level_gate_on_and_off_start_from_the_current_level() {
        let mut env = envelope([0.1, 0.1, 0.1, 0.1], [0.0, 0.0, 0.0, -96.0]);
        env.gate_on();
        for _ in 0..2_400 {
            env.next_value();
        }
        let middle = env.level();
        assert!((middle + 48.0).abs() < 0.1, "{middle}");
        env.gate_off();
        assert!(env.next_value() < middle);
        for _ in 0..2_400 {
            env.next_value();
        }
        let partway = env.level();
        env.gate_on();
        let next = env.next_value();
        assert!(next > partway && next - partway < 0.1, "{partway} → {next}");
    }

    #[test]
    fn test_rate_level_rate_scale_shortens_every_segment() {
        let mut env = envelope([0.01, 0.01, 0.01, 0.01], [0.0, -10.0, -20.0, -96.0]);
        env.set_rate_scale(2.0);
        env.gate_on();
        assert_eq!(samples_in(&mut env, Stage::Attack(0), 10_000), 240);
        // Segment 2 has already started at the old scale; segment 3 takes the new one.
        env.set_rate_scale(f32::NAN);
        assert_eq!(samples_in(&mut env, Stage::Attack(1), 10_000), 240);
        assert_eq!(samples_in(&mut env, Stage::Attack(2), 10_000), 480);
    }

    #[test]
    fn test_rate_level_hold_slews_to_a_new_level_three_and_zero_times_are_one_sample() {
        let mut env = envelope([0.0, -1.0, f32::NAN, 0.0], [0.0, -6.0, -12.0, -96.0]);
        env.gate_on();
        assert_eq!(env.next_value(), 0.0);
        assert_eq!(env.next_value(), -6.0);
        assert_eq!(env.next_value(), -12.0);
        assert_eq!(env.stage(), Stage::Hold);
        env.set([0.0; 4], [0.0, -6.0, -24.0, -96.0], RATE);
        let first = env.next_value();
        assert!(first < -12.0 && first > -12.5, "{first}");
        for _ in 0..1_000 {
            env.next_value();
        }
        assert_eq!(env.level(), -24.0);
        env.gate_off();
        assert_eq!(env.next_value(), -96.0);
        assert!(env.is_idle());
        env.gate_off();
        assert!(env.is_idle());
    }

    #[test]
    fn test_rate_level_works_in_semitones_too() {
        let mut env = envelope([0.01, 0.01, 0.01, 0.01], [12.0, -12.0, 0.0, 0.0]);
        assert_eq!(env.level(), 0.0);
        env.gate_on();
        samples_in(&mut env, Stage::Attack(0), 10_000);
        assert_eq!(env.level(), 12.0);
        samples_in(&mut env, Stage::Attack(1), 10_000);
        assert_eq!(env.level(), -12.0);
    }
}
