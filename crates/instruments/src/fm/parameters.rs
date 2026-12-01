//! The FM synthesizer's parameters (`docs/architecture/instruments.md` "FM Synth",
//! ADR-0177). Their names are the keys saved projects store values by, so once released they
//! never change.

use modulation::Shape;
use signal_graph::{Parameter, ParameterInfo, Scale};

use super::algorithms::{ALGORITHMS, OPERATORS};
use crate::curves::{AMP_DB, CurveSpec, InstrumentCurve, KEY_LEVEL, KEY_RATE, PITCH};
use crate::error::Error;
use crate::synth::{choice, names};

/// The lowest operator or envelope level, in dB: silence.
pub(crate) const SILENT_DB: f32 = AMP_DB.min;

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

/// The curves an FM synth draws, in the order it reads them (`docs/architecture/instruments.md`
/// "Curve envelopes"): the pitch envelope, each operator's envelope, then each operator's
/// keyboard level curve and each one's keyboard rate curve. An operator's default envelope runs
/// from its rest level through the default patch's three levels, holding at the third, and back
/// to rest, each segment a straight line in dB; the keyboard curves are flat at 0.
pub(crate) fn curve_specs() -> Vec<CurveSpec> {
    let mut specs = vec![CurveSpec::envelope(
        "pitch envelope",
        "pitch envelope",
        0,
        (PITCH, "st"),
        InstrumentCurve::lines(&[(0.0, 0.0), (0.1, 0.0)], Some(0)),
    )];
    for (i, patch) in PATCH.iter().enumerate() {
        let n = i + 1;
        let [t1, t2, t3, t4] = patch.times.map(f64::from);
        let [l1, l2, l3, rest] = patch.levels;
        let points = [
            (0.0, rest),
            (t1, l1),
            (t1 + t2, l2),
            (t1 + t2 + t3, l3),
            (t1 + t2 + t3 + t4, rest),
        ];
        specs.push(CurveSpec::envelope(
            format!("op {n} envelope"),
            format!("operator {n} envelope"),
            row(n),
            (AMP_DB, "dB"),
            InstrumentCurve::lines(&points, Some(3)),
        ));
    }
    for (name, label, range) in [
        ("key level", "Level", (KEY_LEVEL, "dB")),
        ("key rate", "Rate", (KEY_RATE, "oct")),
    ] {
        for n in 1..=OPERATORS {
            specs.push(CurveSpec::key(
                (format!("op {n} {name}"), label),
                format!("operator {n} key scaling"),
                row(n),
                range,
                0.0,
            ));
        }
    }
    specs
}

/// The dialog row of operator `n` (from 1).
fn row(n: usize) -> u32 {
    // At most 6.
    #[allow(clippy::cast_possible_truncation)]
    let row = n as u32;
    row
}

/// One operator's parameters: its oscillator, level and sensitivities. Its envelope and
/// keyboard scaling are curves ([`curve_specs`]).
pub(crate) struct OperatorParameters {
    pub mode: Parameter,
    pub ratio: Parameter,
    pub fixed: Parameter,
    pub detune: Parameter,
    pub level: Parameter,
    pub velocity: Parameter,
    pub amp_mod: Parameter,
}

impl OperatorParameters {
    /// Operator `n`'s parameters (from 1), drawn in dialog row `n`.
    fn new(n: usize) -> Result<Self, Error> {
        let patch = &PATCH[n - 1];
        let row = row(n);
        let group = format!("operator {n}");
        let info = |name: &str, min, max, default| {
            ParameterInfo::new(format!("op {n} {name}"), min, max, default)
                .with_label(label(name))
                .with_group(&group)
                .in_row(row)
        };
        let mode = info("mode", 0.0, 1.0, 0.0).with_scale(Scale::Choice(names(&MODES)));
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
    }

    /// Whether the operator is at a fixed frequency.
    pub fn is_fixed(&self) -> bool {
        MODES[choice(self.mode.get(), MODES.len())].1
    }
}

/// Every parameter, in the order they are declared.
pub(crate) struct Parameters {
    pub algorithm: Parameter,
    pub feedback: Parameter,
    pub osc_key_sync: Parameter,
    pub transpose: Parameter,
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
        assert_eq!(infos.len(), 14 + 6 * 7);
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
        assert!(p.all().iter().all(|q| q.info().row_caption.is_none()));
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

    #[test]
    fn test_curve_specs_are_valid_named_once_and_in_their_rows() {
        let specs = curve_specs();
        assert_eq!(specs.len(), 1 + 3 * OPERATORS);
        for (n, spec) in specs.iter().enumerate() {
            assert!(
                specs[..n].iter().all(|s| s.name != spec.name),
                "{}",
                spec.name
            );
            assert_eq!(spec.check(&spec.default), Ok(()), "{}", spec.name);
        }
        assert_eq!(specs[0].row, 0);
        assert_eq!(specs[6].name, "op 6 envelope");
        assert_eq!(specs[6].row, 6);
        assert_eq!(specs[7].name, "op 1 key level");
        assert_eq!(specs[18].name, "op 6 key rate");
        assert_eq!(specs[18].group, "operator 6 key scaling");
    }
}
