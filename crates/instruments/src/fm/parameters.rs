//! The FM synthesizer's parameters (`docs/architecture/instruments.md` "FM synthesizer",
//! ADR-0177). Their names are the keys saved projects store values by, so once released they
//! never change.

use modulation::Shape;
use signal_graph::{Parameter, ParameterInfo, Scale};

use super::algorithms::{ALGORITHMS, OPERATORS};
use super::operator::{CURVES, Curve, KeyScaling};
use crate::error::Error;
use crate::synth::{choice, names};

/// The lowest operator or envelope level, in dB: silence.
pub(crate) const SILENT_DB: f32 = -96.0;
/// The shortest and longest envelope segment, in seconds.
const TIME_RANGE: (f32, f32) = (0.001, 40.0);
/// The range of the pitch envelope's levels, in semitones each way.
const PITCH_RANGE: f32 = 48.0;

/// The frequency modes, in the order of the `op N mode` parameters' choices.
const MODES: [(&str, bool); 2] = [("ratio", false), ("fixed", true)];
/// The index of the ratio mode, which enables `op N ratio`.
const RATIO: u32 = 0;
/// The index of the fixed mode, which enables `op N fixed`.
const FIXED: u32 = 1;

/// The LFO shapes, in the order of the `lfo shape` parameter's choices.
pub(crate) const LFO_SHAPES: [(&str, Shape); 6] = [
    ("triangle", Shape::Triangle),
    ("saw down", Shape::SawDown),
    ("saw up", Shape::SawUp),
    ("square", Shape::Square),
    ("sine", Shape::Sine),
    ("sample and hold", Shape::SampleAndHold),
];

/// The algorithm the default patch uses, numbered from 1: three operator pairs.
const DEFAULT_ALGORITHM: f32 = 5.0;

/// One operator's part of the default patch.
struct Patch {
    ratio: f32,
    detune: f32,
    level: f32,
    velocity: f32,
    times: [f32; 4],
    levels: [f32; 4],
}

/// The default patch, operator 1 first: an original electric-piano-like sound on
/// [`DEFAULT_ALGORITHM`], two detuned pairs with a high tine on operator 4 and a soft sub-octave
/// carrier on operator 5.
const PATCH: [Patch; OPERATORS] = [
    Patch {
        ratio: 1.0,
        detune: 0.0,
        level: 0.0,
        velocity: 0.5,
        times: [0.002, 1.0, 5.0, 0.5],
        levels: [0.0, -10.0, -40.0, SILENT_DB],
    },
    Patch {
        ratio: 1.0,
        detune: 0.0,
        level: -12.0,
        velocity: 0.8,
        times: [0.002, 0.8, 4.0, 0.5],
        levels: [0.0, -14.0, -40.0, SILENT_DB],
    },
    Patch {
        ratio: 1.0,
        detune: 7.0,
        level: 0.0,
        velocity: 0.5,
        times: [0.002, 1.0, 5.0, 0.5],
        levels: [0.0, -10.0, -40.0, SILENT_DB],
    },
    Patch {
        ratio: 14.0,
        detune: 0.0,
        level: -24.0,
        velocity: 0.8,
        times: [0.001, 0.15, 0.6, 0.3],
        levels: [0.0, -36.0, SILENT_DB, SILENT_DB],
    },
    Patch {
        ratio: 0.5,
        detune: 0.0,
        level: -18.0,
        velocity: 0.5,
        times: [0.002, 1.0, 5.0, 0.5],
        levels: [0.0, -10.0, -40.0, SILENT_DB],
    },
    Patch {
        ratio: 1.0,
        detune: 0.0,
        level: SILENT_DB,
        velocity: 0.8,
        times: [0.002, 0.8, 4.0, 0.5],
        levels: [0.0, -14.0, -40.0, SILENT_DB],
    },
];

/// The label shown for an operator parameter named `op N {name}`: `name`, capitalised, as the
/// operator's group heading already names the operator.
fn label(name: &str) -> String {
    let mut chars = name.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// A four-segment envelope's parameters.
pub(crate) struct EnvelopeParameters {
    pub times: [Parameter; 4],
    pub levels: [Parameter; 4],
}

impl EnvelopeParameters {
    /// The eight parameters `{prefix} time 1`–`4` and `{prefix} level 1`–`4`, in `group` and
    /// `row`, the levels from `min` to `max` in `unit`.
    fn new(
        prefix: &str,
        group: &str,
        row: u32,
        (min, max, unit): (f32, f32, &str),
        times: [f32; 4],
        levels: [f32; 4],
    ) -> Result<Self, Error> {
        let time = |n: usize| {
            Parameter::new(
                ParameterInfo::new(
                    format!("{prefix} time {}", n + 1),
                    TIME_RANGE.0,
                    TIME_RANGE.1,
                    times[n],
                )
                .with_label(format!("Time {}", n + 1))
                .with_unit("s")
                .with_scale(Scale::Logarithmic)
                .with_group(group)
                .in_row(row),
            )
        };
        let level = |n: usize| {
            Parameter::new(
                ParameterInfo::new(format!("{prefix} level {}", n + 1), min, max, levels[n])
                    .with_label(format!("Level {}", n + 1))
                    .with_unit(unit)
                    .with_group(group)
                    .in_row(row),
            )
        };
        Ok(EnvelopeParameters {
            times: [time(0)?, time(1)?, time(2)?, time(3)?],
            levels: [level(0)?, level(1)?, level(2)?, level(3)?],
        })
    }

    fn all(&self) -> impl Iterator<Item = &Parameter> {
        self.times.iter().chain(&self.levels)
    }

    /// The times, in seconds.
    pub fn times(&self) -> [f32; 4] {
        self.times.each_ref().map(Parameter::get)
    }

    /// The levels.
    pub fn levels(&self) -> [f32; 4] {
        self.levels.each_ref().map(Parameter::get)
    }
}

/// One operator's parameters: its oscillator, envelope and keyboard scaling.
pub(crate) struct OperatorParameters {
    pub mode: Parameter,
    pub ratio: Parameter,
    pub fixed: Parameter,
    pub detune: Parameter,
    pub level: Parameter,
    pub velocity: Parameter,
    pub amp_mod: Parameter,
    pub envelope: EnvelopeParameters,
    pub break_point: Parameter,
    pub depth: [Parameter; 2],
    pub curve: [Parameter; 2],
    pub rate_scaling: Parameter,
}

impl OperatorParameters {
    /// Operator `n`'s parameters (from 1), drawn in dialog row `n`.
    fn new(n: usize) -> Result<Self, Error> {
        let patch = &PATCH[n - 1];
        // At most 6.
        #[allow(clippy::cast_possible_truncation)]
        let row = n as u32;
        let group = format!("operator {n}");
        let info = |name: &str, min, max, default| {
            ParameterInfo::new(format!("op {n} {name}"), min, max, default)
                .with_label(label(name))
                .with_group(&group)
                .in_row(row)
        };
        let mut mode = info("mode", 0.0, 1.0, 0.0).with_scale(Scale::Choice(names(&MODES)));
        if n == 1 {
            mode = mode.with_row_caption("Operators");
        }
        let scaling_group = format!("operator {n} key scaling");
        let scaling = |name: &str, min, max, default| {
            ParameterInfo::new(format!("op {n} {name}"), min, max, default)
                .with_label(label(name))
                .with_group(&scaling_group)
                .in_row(row)
        };
        let curve = |side: &str| {
            Parameter::new(
                scaling(&format!("{side} curve"), 0.0, 3.0, 0.0)
                    .with_scale(Scale::Choice(names(&CURVES))),
            )
        };
        let depth = |side: &str| {
            Parameter::new(scaling(&format!("{side} depth"), 0.0, 48.0, 0.0).with_unit("dB"))
        };
        Ok(OperatorParameters {
            mode: Parameter::new(mode)?,
            ratio: Parameter::new(
                info("ratio", 0.5, 32.0, patch.ratio)
                    .with_scale(Scale::Logarithmic)
                    .enabled_while(format!("op {n} mode"), &[RATIO]),
            )?,
            fixed: Parameter::new(
                info("fixed", 1.0, 10_000.0, 440.0)
                    .with_unit("Hz")
                    .with_scale(Scale::Logarithmic)
                    .enabled_while(format!("op {n} mode"), &[FIXED]),
            )?,
            detune: Parameter::new(info("detune", -50.0, 50.0, patch.detune).with_unit("cents"))?,
            level: Parameter::new(info("level", SILENT_DB, 0.0, patch.level).with_unit("dB"))?,
            velocity: Parameter::new(info("velocity", 0.0, 1.0, patch.velocity))?,
            amp_mod: Parameter::new(info("amp mod", 0.0, 1.0, 0.0))?,
            envelope: EnvelopeParameters::new(
                &format!("op {n}"),
                &format!("operator {n} envelope"),
                row,
                (SILENT_DB, 0.0, "dB"),
                patch.times,
                patch.levels,
            )?,
            break_point: Parameter::new(
                scaling("break point", 0.0, 127.0, 60.0).with_scale(Scale::Integer),
            )?,
            depth: [depth("left")?, depth("right")?],
            curve: [curve("left")?, curve("right")?],
            rate_scaling: Parameter::new(scaling("rate scaling", 0.0, 1.0, 0.0))?,
        })
    }

    fn all(&self) -> impl Iterator<Item = &Parameter> {
        [
            &self.mode,
            &self.ratio,
            &self.fixed,
            &self.detune,
            &self.level,
            &self.velocity,
            &self.amp_mod,
        ]
        .into_iter()
        .chain(self.envelope.all())
        .chain([
            &self.break_point,
            &self.depth[0],
            &self.depth[1],
            &self.curve[0],
            &self.curve[1],
            &self.rate_scaling,
        ])
    }

    /// Whether the operator is at a fixed frequency.
    pub fn is_fixed(&self) -> bool {
        MODES[choice(self.mode.get(), MODES.len())].1
    }

    /// The keyboard level scaling as set.
    pub fn key_scaling(&self) -> KeyScaling {
        let curve = |p: &Parameter| -> Curve { CURVES[choice(p.get(), CURVES.len())].1 };
        KeyScaling {
            break_point: self.break_point.get(),
            depth: [self.depth[0].get(), self.depth[1].get()],
            curve: [curve(&self.curve[0]), curve(&self.curve[1])],
        }
    }
}

/// Every parameter, in the order they are declared.
pub(crate) struct Parameters {
    pub algorithm: Parameter,
    pub feedback: Parameter,
    pub osc_key_sync: Parameter,
    pub transpose: Parameter,
    pub pitch_envelope: EnvelopeParameters,
    pub lfo_rate: Parameter,
    pub lfo_delay: Parameter,
    pub lfo_shape: Parameter,
    pub lfo_key_sync: Parameter,
    pub lfo_pitch_depth: Parameter,
    pub lfo_amp_depth: Parameter,
    pub pitch_mod_sensitivity: Parameter,
    pub operators: [OperatorParameters; OPERATORS],
    pub bend_range: Parameter,
    pub voices: Parameter,
    pub gain: Parameter,
}

impl Parameters {
    pub fn new() -> Result<Self, Error> {
        let algorithm = |name: &str, min, max, default| {
            ParameterInfo::new(name, min, max, default).with_group("algorithm")
        };
        let lfo = |name: &str, min, max, default| {
            ParameterInfo::new(name, min, max, default).with_group("lfo")
        };
        let numbers: Vec<String> = (1..=ALGORITHMS.len()).map(|n| n.to_string()).collect();
        Ok(Parameters {
            // The choice's index is the algorithm's number less one.
            #[allow(clippy::cast_precision_loss)] // 32 algorithms
            algorithm: Parameter::new(
                algorithm(
                    "algorithm",
                    0.0,
                    (ALGORITHMS.len() - 1) as f32,
                    DEFAULT_ALGORITHM - 1.0,
                )
                .with_scale(Scale::Choice(numbers))
                .stopped_only(),
            )?,
            feedback: Parameter::new(algorithm("feedback", 0.0, 1.0, 0.0))?,
            osc_key_sync: Parameter::new(
                algorithm("osc key sync", 0.0, 1.0, 1.0).with_scale(Scale::Toggle),
            )?,
            transpose: Parameter::new(
                algorithm("transpose", -24.0, 24.0, 0.0)
                    .with_unit("st")
                    .with_scale(Scale::Integer),
            )?,
            pitch_envelope: EnvelopeParameters::new(
                "pitch",
                "pitch envelope",
                0,
                (-PITCH_RANGE, PITCH_RANGE, "st"),
                [0.01, 0.1, 0.1, 0.1],
                [0.0; 4],
            )?,
            lfo_rate: Parameter::new(
                lfo("lfo rate", 0.01, 50.0, 5.0)
                    .with_unit("Hz")
                    .with_scale(Scale::Logarithmic),
            )?,
            lfo_delay: Parameter::new(lfo("lfo delay", 0.0, 5.0, 0.0).with_unit("s"))?,
            lfo_shape: Parameter::new(
                lfo("lfo shape", 0.0, 5.0, 0.0).with_scale(Scale::Choice(names(&LFO_SHAPES))),
            )?,
            lfo_key_sync: Parameter::new(
                lfo("lfo key sync", 0.0, 1.0, 0.0).with_scale(Scale::Toggle),
            )?,
            lfo_pitch_depth: Parameter::new(lfo("lfo pitch depth", 0.0, 1.0, 0.0))?,
            lfo_amp_depth: Parameter::new(lfo("lfo amp depth", 0.0, 1.0, 0.0))?,
            pitch_mod_sensitivity: Parameter::new(lfo("pitch mod sensitivity", 0.0, 1.0, 0.5))?,
            operators: [
                OperatorParameters::new(1)?,
                OperatorParameters::new(2)?,
                OperatorParameters::new(3)?,
                OperatorParameters::new(4)?,
                OperatorParameters::new(5)?,
                OperatorParameters::new(6)?,
            ],
            bend_range: Parameter::new(
                ParameterInfo::new("bend range", 0.0, 24.0, 2.0)
                    .with_unit("st")
                    .with_step(1.0),
            )?,
            voices: Parameter::new(
                ParameterInfo::new("voices", 1.0, 16.0, 8.0).with_scale(Scale::Integer),
            )?,
            gain: Parameter::new(ParameterInfo::new("gain", -48.0, 12.0, -12.0).with_unit("dB"))?,
        })
    }

    /// Every parameter, in declaration order.
    pub fn all(&self) -> Vec<Parameter> {
        let mut all: Vec<Parameter> = vec![
            self.algorithm.clone(),
            self.feedback.clone(),
            self.osc_key_sync.clone(),
            self.transpose.clone(),
        ];
        all.extend(self.pitch_envelope.all().cloned());
        all.extend([
            self.lfo_rate.clone(),
            self.lfo_delay.clone(),
            self.lfo_shape.clone(),
            self.lfo_key_sync.clone(),
            self.lfo_pitch_depth.clone(),
            self.lfo_amp_depth.clone(),
            self.pitch_mod_sensitivity.clone(),
        ]);
        for op in &self.operators {
            all.extend(op.all().cloned());
        }
        all.extend([
            self.bend_range.clone(),
            self.voices.clone(),
            self.gain.clone(),
        ]);
        all
    }

    /// The algorithm as set, from 0.
    pub fn algorithm_index(&self) -> usize {
        choice(self.algorithm.get(), ALGORITHMS.len())
    }

    /// The LFO shape as set.
    pub fn lfo_shape(&self) -> Shape {
        LFO_SHAPES[choice(self.lfo_shape.get(), LFO_SHAPES.len())].1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parameter_names_are_unique_and_only_stepped_ones_are_not_automatable()
    -> Result<(), Error> {
        let infos: Vec<ParameterInfo> = Parameters::new()?
            .all()
            .iter()
            .map(|p| p.info().clone())
            .collect();
        for (n, info) in infos.iter().enumerate() {
            assert!(
                infos[..n].iter().all(|i| i.name != info.name),
                "{}",
                info.name
            );
            assert_eq!(
                info.is_automatable(),
                !info.scale.is_stepped(),
                "{}",
                info.name
            );
        }
        assert_eq!(infos.len(), 22 + 6 * 21);
        Ok(())
    }

    #[test]
    fn test_operators_are_one_row_each_aligned_under_the_globals() -> Result<(), Error> {
        let p = Parameters::new()?;
        assert_eq!(p.algorithm.info().row, 0);
        assert_eq!(p.lfo_rate.info().row, 0);
        assert!(p.algorithm.info().stopped_only);
        for (i, op) in p.operators.iter().enumerate() {
            for parameter in op.all() {
                assert_eq!(
                    parameter.info().row as usize,
                    i + 1,
                    "{}",
                    parameter.info().name
                );
            }
        }
        assert_eq!(
            p.operators[2].amp_mod.info().label.as_deref(),
            Some("Amp mod")
        );
        assert_eq!(
            p.operators[5].envelope.levels[3].info().label.as_deref(),
            Some("Level 4")
        );
        assert_eq!(
            p.pitch_envelope.times[0].info().label.as_deref(),
            Some("Time 1")
        );
        let caption = p.operators[0].mode.info().row_caption.as_deref();
        assert_eq!(caption, Some("Operators"));
        Ok(())
    }

    #[test]
    fn test_ratio_and_fixed_are_enabled_by_the_mode() -> Result<(), Error> {
        let p = Parameters::new()?;
        for op in &p.operators {
            assert!(op.ratio.info().is_enabled(|_| 0.0));
            assert!(!op.ratio.info().is_enabled(|_| 1.0));
            assert!(op.fixed.info().is_enabled(|_| 1.0));
            assert!(!op.fixed.info().is_enabled(|_| 0.0));
            assert!(!op.is_fixed());
            op.mode.set(1.0);
            assert!(op.is_fixed());
        }
        assert_eq!(p.algorithm_index(), 4);
        Ok(())
    }
}
