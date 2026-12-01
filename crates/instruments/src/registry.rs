//! The built-in instruments by stable kind id: what each is called, its parameters and its
//! curves (`docs/architecture/signal-graph.md` "Instruments").

use std::collections::BTreeMap;
use std::sync::Arc;

use modulation::InstrumentCurveError;
use signal_graph::{Node, NodeData, ParameterInfo};

use crate::curves::{BakedCurves, CurveSpec, InstrumentCurve, MAX_CURVES};
use crate::fm::{self, Fm};
use crate::note_curve::NoteCurve;
use crate::sampler::{Sampler, Zone};
use crate::synth::{self, Synth};

/// Builds one instrument kind's note curve from its parameter values (in the order the
/// instrument declares them) and its drawn curves by name, at a sample rate in Hz; `None` for
/// values of the wrong length.
pub type NoteCurveFn = fn(&[f32], &BTreeMap<String, InstrumentCurve>, u32) -> Option<NoteCurve>;

/// A built-in instrument kind.
#[derive(Debug, Clone, Copy)]
pub struct InstrumentKind {
    /// The stable id saved projects name it by, such as `"synth"`.
    pub id: &'static str,
    /// The name shown for it, such as `"Subtractive Synth"`.
    pub name: &'static str,
    /// Builds a new instrument of this kind at its defaults, ready to add to a graph; `None` if
    /// it cannot be made. Allocates.
    pub build: fn() -> Option<Box<dyn Node>>,
    /// Builds the note its parameter values play, for its display; `None` for a kind with no
    /// note display (`docs/architecture/effect-displays.md` "Synth note display").
    pub display: Option<NoteCurveFn>,
    /// The curves it draws, in the order it reads them
    /// (`docs/architecture/instruments.md` "Curve envelopes"). Allocates.
    pub curves: fn() -> Vec<CurveSpec>,
}

/// Every built-in instrument kind, in the order a menu lists them: alphabetical by name.
pub const INSTRUMENTS: &[InstrumentKind] = &[
    InstrumentKind {
        id: "fm",
        name: "FM Synth",
        build: build_fm,
        display: Some(fm::note_curve),
        curves: fm::curve_specs,
    },
    InstrumentKind {
        id: "sampler",
        name: "Sampler",
        build: build_empty_sampler,
        display: None,
        curves: Vec::new,
    },
    InstrumentKind {
        id: "synth",
        name: "Subtractive Synth",
        build: build_synth,
        display: Some(synth::note_curve),
        curves: synth::curve_specs,
    },
];

fn build_fm() -> Option<Box<dyn Node>> {
    Fm::new().ok().map(|s| Box::new(s) as Box<dyn Node>)
}

fn build_synth() -> Option<Box<dyn Node>> {
    Synth::new().ok().map(|s| Box::new(s) as Box<dyn Node>)
}

/// A sampler with no zones, which is silent until the engine bridge builds one with its zones.
fn build_empty_sampler() -> Option<Box<dyn Node>> {
    sampler(Arc::from([]))
}

/// A new sampler playing `zones` (`docs/architecture/instruments.md` "Sampler"), at its
/// defaults. Allocates.
pub fn sampler(zones: Arc<[Zone]>) -> Option<Box<dyn Node>> {
    Sampler::new(zones)
        .ok()
        .map(|s| Box::new(s) as Box<dyn Node>)
}

/// A new instrument of kind `kind` at its defaults, or `None` if this build does not know it.
/// Allocates.
pub fn instrument(kind: &str) -> Option<Box<dyn Node>> {
    (INSTRUMENTS.iter().find(|i| i.id == kind)?.build)()
}

/// The name shown for instrument kind `kind`, or `None` if this build does not know it.
pub fn display_name(kind: &str) -> Option<&'static str> {
    INSTRUMENTS.iter().find(|i| i.id == kind).map(|i| i.name)
}

/// The note an instrument of kind `kind` plays with its parameters at `values` (in the order
/// [`parameter_infos`] gives them) and `curves` drawn, in a project at `sample_rate` Hz, for its
/// display. `None` for a kind with no note display or one this build does not know, or for
/// `values` of the wrong length.
///
/// Cheap: it copies the values and curves, and the note is rendered only when the curve is
/// read.
pub fn note_curve(
    kind: &str,
    values: &[f32],
    curves: &BTreeMap<String, InstrumentCurve>,
    sample_rate: u32,
) -> Option<NoteCurve> {
    let build = INSTRUMENTS.iter().find(|i| i.id == kind)?.display?;
    build(values, curves, sample_rate)
}

/// The curves instrument kind `kind` draws, in the order it reads them; empty for a kind that
/// draws none, `None` for a kind this build does not know. Allocates.
pub fn curve_specs(kind: &str) -> Option<Vec<CurveSpec>> {
    INSTRUMENTS
        .iter()
        .find(|i| i.id == kind)
        .map(|i| (i.curves)())
}

/// Why an instrument node's curves are refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CurveCheckError {
    /// The kind draws no curve of this name.
    #[error("the instrument has no curve named {0:?}")]
    UnknownCurve(String),
    /// A node of an unknown kind carries more than [`MAX_CURVES`] curves.
    #[error("too many curves")]
    TooManyCurves,
    /// The curve of this name breaks a rule.
    #[error("curve {name:?}: {error}")]
    Invalid {
        /// The curve's name.
        name: String,
        /// The rule it breaks.
        error: InstrumentCurveError,
    },
}

/// Checks the curves of an instrument node of kind `kind`: for a kind this build knows, each
/// must be one the kind declares and valid for it ([`CurveSpec::check`]); for a kind it does
/// not know, at most [`MAX_CURVES`] curves, each within [`InstrumentCurve::check_limits`].
/// Allocates.
///
/// # Errors
///
/// The first [`CurveCheckError`] found.
pub fn check_curves(
    kind: &str,
    curves: &BTreeMap<String, InstrumentCurve>,
) -> Result<(), CurveCheckError> {
    if curves.is_empty() {
        return Ok(());
    }
    let invalid = |name: &str, error| CurveCheckError::Invalid {
        name: name.to_owned(),
        error,
    };
    let Some(specs) = curve_specs(kind) else {
        if curves.len() > MAX_CURVES {
            return Err(CurveCheckError::TooManyCurves);
        }
        return curves
            .iter()
            .try_for_each(|(name, c)| c.check_limits().map_err(|e| invalid(name, e)));
    };
    for (name, curve) in curves {
        let spec = specs
            .iter()
            .find(|s| &s.name == name)
            .ok_or_else(|| CurveCheckError::UnknownCurve(name.clone()))?;
        spec.check(curve).map_err(|e| invalid(name, e))?;
    }
    Ok(())
}

/// `curves` baked for an instrument of kind `kind`, as the data its node takes
/// (`signal_graph::Graph::set_node_data`): every curve it declares, the drawn one where valid and
/// its default otherwise. `None` for a kind this build does not know or one that draws no
/// curves. Allocates; off the audio thread.
pub fn bake_curves(kind: &str, curves: &BTreeMap<String, InstrumentCurve>) -> Option<NodeData> {
    let specs = curve_specs(kind).filter(|s| !s.is_empty())?;
    Some(Arc::new(BakedCurves::bake(&specs, curves)))
}

/// The parameters of instrument kind `kind`, or `None` if this build does not know it.
/// Allocates: builds the instrument to ask it.
pub fn parameter_infos(kind: &str) -> Option<Vec<ParameterInfo>> {
    instrument(kind).map(|node| node.parameters().iter().map(|p| p.info().clone()).collect())
}

/// The default values of instrument kind `kind`'s parameters with `changes` set by name, for
/// tests; `None` for a kind this build does not know.
#[cfg(test)]
pub(crate) fn values_with(kind: &str, changes: &[(&str, f32)]) -> Option<Vec<f32>> {
    let infos = parameter_infos(kind)?;
    Some(
        infos
            .iter()
            .map(|info| {
                changes
                    .iter()
                    .find(|(name, _)| *name == info.name)
                    .map_or(info.default, |&(_, value)| value)
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use std::error::Error;

    use audio_buffers::Layout;
    use signal_graph::PortType;

    use super::*;

    #[test]
    fn test_instruments_are_listed_alphabetically() {
        let names: Vec<String> = INSTRUMENTS.iter().map(|k| k.name.to_lowercase()).collect();
        assert!(names.is_sorted(), "{names:?}");
    }

    #[test]
    fn test_check_curves() {
        let mut curves = BTreeMap::new();
        assert_eq!(check_curves("synth", &curves), Ok(()));
        curves.insert(
            "amp envelope".to_owned(),
            InstrumentCurve::lines(&[(0.0, -96.0), (1.0, 0.0)], None),
        );
        assert_eq!(check_curves("synth", &curves), Ok(()));
        curves.insert(
            "nope".to_owned(),
            InstrumentCurve::lines(&[(0.0, 0.0)], None),
        );
        assert_eq!(
            check_curves("synth", &curves),
            Err(CurveCheckError::UnknownCurve("nope".to_owned()))
        );
        // An unknown kind keeps any curve within the limits.
        assert_eq!(check_curves("no-such-instrument", &curves), Ok(()));
        curves.insert("bad".to_owned(), InstrumentCurve::default());
        assert!(check_curves("no-such-instrument", &curves).is_err());
        let loud = BTreeMap::from([(
            "amp envelope".to_owned(),
            InstrumentCurve::lines(&[(0.0, 6.0)], None),
        )]);
        assert!(matches!(
            check_curves("synth", &loud),
            Err(CurveCheckError::Invalid { .. })
        ));
    }

    #[test]
    fn test_bake_curves_fits_the_kind() -> Result<(), Box<dyn Error>> {
        let none = BTreeMap::new();
        for kind in ["synth", "fm"] {
            let data = bake_curves(kind, &none).ok_or("no curves")?;
            let mut node = instrument(kind).ok_or("no node")?;
            let back = node.set_data(data).ok_or("nothing back")?;
            // The node took them and gave back its own defaults.
            assert!(back.downcast::<BakedCurves>().is_ok(), "{kind}");
            let wrong: NodeData = Arc::new(0.0_f32);
            assert!(node.set_data(wrong).is_some());
        }
        assert!(bake_curves("sampler", &none).is_none());
        assert!(bake_curves("no-such-instrument", &none).is_none());
        Ok(())
    }

    #[test]
    fn test_instrument_unknown_kind_is_none() {
        assert!(instrument("no-such-instrument").is_none());
        assert!(display_name("no-such-instrument").is_none());
        assert!(parameter_infos("no-such-instrument").is_none());
    }

    #[test]
    fn test_instruments_ids_are_unique_and_build() {
        for (n, kind) in INSTRUMENTS.iter().enumerate() {
            assert!(
                INSTRUMENTS[..n].iter().all(|k| k.id != kind.id),
                "{}",
                kind.id
            );
            let node = instrument(kind.id);
            assert!(node.is_some(), "{} does not build", kind.id);
        }
    }

    #[test]
    fn test_instruments_have_event_input_and_stereo_output() -> Result<(), Box<dyn Error>> {
        for kind in INSTRUMENTS {
            let node = instrument(kind.id).ok_or(format!("{} does not build", kind.id))?;
            assert_eq!(node.inputs()[0].kind, PortType::Event, "{}", kind.id);
            assert_eq!(node.outputs()[0].kind, PortType::Audio, "{}", kind.id);
            assert_eq!(node.outputs()[0].layout, Layout::Stereo, "{}", kind.id);
            let infos = parameter_infos(kind.id).unwrap_or_default();
            signal_graph::check_conditions(&infos).map_err(|e| format!("{}: {e}", kind.id))?;
        }
        Ok(())
    }
}
