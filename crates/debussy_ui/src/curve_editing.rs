//! The node dialog's curve editor: which instrument curve it shows, the selected anchor, and the
//! drag under way, applied live and recorded as one undo step on release
//! (`docs/architecture/node-dialogs.md` "Curve editor", ADR-0182). Like
//! [`NodeDialog`](crate::node_dialog::NodeDialog) it holds no session: it reads the project and
//! returns [`Command`]s.

use std::collections::BTreeMap;

use instruments::{CurveSpec, InstrumentCurve};
use project_model::{Edit, NodeId, NodeKind, State};

use crate::curve_edit::Side;
use crate::curve_lane::Grab;
use crate::instrument_curve_edit as edit;
use crate::node_dialog::Command;

/// A press in the curve editor.
#[derive(Debug, Clone, PartialEq)]
pub struct CurvePress {
    /// Where, on the curve's x axis: seconds or a note number.
    pub x: f64,
    /// Where, on its value axis.
    pub value: f32,
    /// The anchor or handle it caught, if any.
    pub hit: Option<Grab>,
    /// The editor's pixels per unit of x and of value at what it caught, for linked handles.
    pub scale: (f64, f64),
    /// The x the editor shows across its width, kept while a drag lasts.
    pub extent: f64,
    /// Whether ⌘ was held: a press on an anchor sets or clears the sustain there.
    pub sustain: bool,
}

/// A drag of an anchor or handle, not yet recorded.
#[derive(Debug, Clone, PartialEq)]
struct CurveDrag {
    /// What was grabbed.
    grab: Grab,
    /// Where the press was: an x and a value.
    press: (f64, f32),
    /// The editor's pixels per unit of x and of value at the grab.
    scale: (f64, f64),
    /// The x the editor showed when the drag began.
    extent: f64,
    /// The curve when the drag began.
    origin: InstrumentCurve,
    /// The curve as last dragged to a valid shape: shown and played, not yet recorded.
    live: InstrumentCurve,
}

/// The curve the dialog's editor shows in place of the parameters.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CurveEditing {
    /// The instrument node.
    node: NodeId,
    /// The curve's name, as its kind declares it.
    name: String,
    /// The selected anchor, whose handles are shown and which Delete removes.
    selected: Option<usize>,
    /// The drag under way.
    drag: Option<CurveDrag>,
}

/// The kind and curves of instrument `node` in `state`.
fn instrument(state: &State, node: NodeId) -> Option<(&str, &BTreeMap<String, InstrumentCurve>)> {
    match &state.node(node)?.kind {
        NodeKind::Instrument { kind, curves, .. } => Some((kind, curves)),
        _ => None,
    }
}

/// The spec of instrument kind `kind`'s curve `name`.
pub(crate) fn spec(kind: &str, name: &str) -> Option<CurveSpec> {
    instruments::curve_specs(kind)?
        .into_iter()
        .find(|s| s.name == name)
}

impl CurveEditing {
    /// The editor on instrument `node`'s curve `name`; `None` if its kind declares no such
    /// curve.
    pub(crate) fn open(state: &State, node: NodeId, name: String) -> Option<CurveEditing> {
        let (kind, _) = instrument(state, node)?;
        spec(kind, &name)?;
        Some(CurveEditing {
            node,
            name,
            selected: None,
            drag: None,
        })
    }

    /// The instrument node.
    pub(crate) fn node(&self) -> NodeId {
        self.node
    }

    /// The selected anchor, if any.
    pub(crate) fn selected(&self) -> Option<usize> {
        self.selected
    }

    /// Whether a drag is under way.
    pub(crate) fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// The x the editor keeps across its width while a drag lasts.
    pub(crate) fn drag_extent(&self) -> Option<f64> {
        self.drag.as_ref().map(|d| d.extent)
    }

    /// The curve's spec and the curve as shown: the drag's live shape, else the node's curve
    /// (or its default).
    pub(crate) fn curve(&self, state: &State) -> Option<(CurveSpec, InstrumentCurve)> {
        let (kind, curves) = instrument(state, self.node)?;
        let spec = spec(kind, &self.name)?;
        let curve = match &self.drag {
            Some(drag) => drag.live.clone(),
            None => spec.pick(curves).clone(),
        };
        Some((spec, curve))
    }

    /// `stored`, the node's curves, with the drag's live shape in place of the edited one.
    pub(crate) fn shown_curves(
        &self,
        stored: &BTreeMap<String, InstrumentCurve>,
    ) -> BTreeMap<String, InstrumentCurve> {
        let mut curves = stored.clone();
        if let Some(drag) = &self.drag {
            curves.insert(self.name.clone(), drag.live.clone());
        }
        curves
    }

    /// The edit setting the curve to `curve` (`None`: its default) as one undo step.
    fn set(&self, curve: Option<InstrumentCurve>) -> Command {
        Command::Edit(Edit::SetInstrumentCurve {
            node: self.node,
            name: self.name.clone(),
            curve,
        })
    }

    /// A press: ⌘ on an anchor sets or clears the sustain there; on an anchor or handle, selects
    /// it and starts dragging it; elsewhere adds an anchor there and selects it.
    pub(crate) fn press(&mut self, state: &State, press: &CurvePress) -> Vec<Command> {
        let Some((spec, curve)) = self.curve(state) else {
            return Vec::new();
        };
        match press.hit {
            Some(Grab::Anchor(i)) if press.sustain => {
                self.selected = Some(i);
                edit::toggle_sustain(&spec, &curve, i)
                    .map(|next| self.set(Some(next)))
                    .into_iter()
                    .collect()
            }
            Some(grab) => {
                let (Grab::Anchor(i) | Grab::In(i) | Grab::Out(i)) = grab;
                self.selected = Some(i);
                self.drag = Some(CurveDrag {
                    grab,
                    press: (press.x, press.value),
                    scale: press.scale,
                    extent: press.extent,
                    origin: curve.clone(),
                    live: curve,
                });
                Vec::new()
            }
            None => match edit::add(&spec, &curve, press.x, press.value) {
                Some((next, i)) => {
                    self.selected = Some(i);
                    vec![self.set(Some(next))]
                }
                None => Vec::new(),
            },
        }
    }

    /// The pointer, dragging from a press, is at `x` and `value`: the grabbed anchor or handle
    /// moves by as much as the pointer has, `alt` breaking a handle's link, and the node plays
    /// the new shape. A shape that is not a valid curve is ignored, so the drag stays at its last
    /// valid place.
    pub(crate) fn drag_to(&mut self, state: &State, x: f64, value: f32, alt: bool) -> Vec<Command> {
        let Some((kind, stored)) = instrument(state, self.node) else {
            return Vec::new();
        };
        let Some(spec) = spec(kind, &self.name) else {
            return Vec::new();
        };
        let Some(drag) = &mut self.drag else {
            return Vec::new();
        };
        let (dx, dy) = (x - drag.press.0, value - drag.press.1);
        let origin = &drag.origin;
        let moved = match drag.grab {
            Grab::Anchor(i) => origin
                .anchors
                .get(i)
                .and_then(|a| edit::move_anchor(&spec, origin, i, a.x + dx, a.value + dy)),
            Grab::In(i) | Grab::Out(i) => origin.anchors.get(i).and_then(|a| {
                let (side, handle) = match drag.grab {
                    Grab::In(_) => (Side::In, a.in_handle),
                    _ => (Side::Out, a.out_handle),
                };
                let offset = (handle.dx + dx, handle.dy + dy);
                edit::move_handle(&spec, origin, i, side, offset, !alt, drag.scale)
            }),
        };
        match moved {
            Some(next) if next != drag.live => {
                drag.live = next;
                let curves = self.shown_curves(stored);
                vec![Command::DrawLive {
                    node: self.node,
                    curves,
                }]
            }
            _ => Vec::new(),
        }
    }

    /// Ends a drag, recording its shape as one step if it changed.
    pub(crate) fn release(&mut self) -> Vec<Command> {
        match self.drag.take() {
            Some(drag) if drag.live != drag.origin => vec![self.set(Some(drag.live))],
            _ => Vec::new(),
        }
    }

    /// Removes the selected anchor as one step, if it may go.
    pub(crate) fn remove_selected(&mut self, state: &State) -> Vec<Command> {
        let (Some(i), Some((spec, curve))) = (self.selected, self.curve(state)) else {
            return Vec::new();
        };
        self.selected = None;
        edit::remove(&spec, &curve, i)
            .map(|next| self.set(Some(next)))
            .into_iter()
            .collect()
    }

    /// Puts the curve back to its kind's default as one step; nothing if it already is.
    pub(crate) fn reset(&mut self, state: &State) -> Vec<Command> {
        self.selected = None;
        self.drag = None;
        match instrument(state, self.node) {
            Some((_, curves)) if curves.contains_key(&self.name) => vec![self.set(None)],
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use project_model::Session;

    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    /// A session with a synth, and its id.
    fn synth() -> Result<(Session, NodeId), Box<dyn std::error::Error>> {
        let mut session = Session::new();
        let node = session.add_node(NodeKind::Instrument {
            kind: "synth".to_owned(),
            parameters: BTreeMap::new(),
            zones: Vec::new(),
            curves: BTreeMap::new(),
        })?;
        Ok((session, node))
    }

    /// Applies the edits among `commands` to `session`.
    fn apply(session: &mut Session, commands: Vec<Command>) -> TestResult {
        for command in commands {
            if let Command::Edit(edit) = command {
                session.apply(edit)?;
            }
        }
        Ok(())
    }

    fn press(x: f64, value: f32, hit: Option<Grab>) -> CurvePress {
        CurvePress {
            x,
            value,
            hit,
            scale: (100.0, 2.0),
            extent: 1.0,
            sustain: false,
        }
    }

    #[test]
    fn test_open_refuses_a_curve_the_kind_does_not_declare() -> TestResult {
        let (session, node) = synth()?;
        let state = session.state();
        assert!(CurveEditing::open(state, node, "amp envelope".to_owned()).is_some());
        assert!(CurveEditing::open(state, node, "op 1 envelope".to_owned()).is_none());
        Ok(())
    }

    #[test]
    fn test_press_off_the_curve_adds_and_selects_an_anchor() -> TestResult {
        let (mut session, node) = synth()?;
        let mut editing =
            CurveEditing::open(session.state(), node, "amp envelope".to_owned()).ok_or("none")?;
        let before = editing.curve(session.state()).ok_or("no curve")?.1;
        let commands = editing.press(session.state(), &press(0.7, -50.0, None));
        apply(&mut session, commands)?;
        let after = editing.curve(session.state()).ok_or("no curve")?.1;
        assert_eq!(after.anchors.len(), before.anchors.len() + 1);
        let i = editing.selected().ok_or("nothing selected")?;
        assert_eq!(after.anchors[i].x, 0.7);
        // Delete takes it out again.
        let commands = editing.remove_selected(session.state());
        apply(&mut session, commands)?;
        assert_eq!(editing.curve(session.state()).ok_or("no curve")?.1, before);
        Ok(())
    }

    #[test]
    fn test_drag_is_live_and_release_records_one_edit() -> TestResult {
        let (mut session, node) = synth()?;
        let mut editing =
            CurveEditing::open(session.state(), node, "amp envelope".to_owned()).ok_or("none")?;
        let (_, before) = editing.curve(session.state()).ok_or("no curve")?;
        let last = before.anchors.len() - 1;
        let at = before.anchors[last];
        let grab = press(at.x, at.value, Some(Grab::Anchor(last)));
        assert_eq!(editing.press(session.state(), &grab), []);
        assert!(editing.is_dragging());
        assert_eq!(editing.drag_extent(), Some(1.0));
        let live = editing.drag_to(session.state(), at.x + 0.5, at.value, false);
        let Some(Command::DrawLive { node: to, curves }) = live.first() else {
            return Err("no live draw".into());
        };
        assert_eq!(*to, node);
        let dragged = curves.get("amp envelope").ok_or("not drawn")?;
        assert!((dragged.anchors[last].x - (at.x + 0.5)).abs() < 1e-12);
        // Nothing is recorded until release, which records one edit.
        assert!(
            instrument(session.state(), node)
                .ok_or("no synth")?
                .1
                .is_empty()
        );
        let recorded = editing.release();
        assert_eq!(recorded.len(), 1);
        apply(&mut session, recorded)?;
        assert_eq!(
            editing.curve(session.state()).ok_or("no curve")?.1,
            *dragged
        );
        assert_eq!(editing.release(), []);
        Ok(())
    }

    #[test]
    fn test_command_press_toggles_sustain_and_reset_restores_the_default() -> TestResult {
        let (mut session, node) = synth()?;
        let mut editing =
            CurveEditing::open(session.state(), node, "amp envelope".to_owned()).ok_or("none")?;
        let (spec, before) = editing.curve(session.state()).ok_or("no curve")?;
        let sustain = before.sustain.ok_or("no sustain")?;
        let toggle = CurvePress {
            sustain: true,
            ..press(0.0, 0.0, Some(Grab::Anchor(sustain)))
        };
        let commands = editing.press(session.state(), &toggle);
        apply(&mut session, commands)?;
        assert_eq!(
            editing.curve(session.state()).ok_or("no curve")?.1.sustain,
            None
        );
        let commands = editing.reset(session.state());
        apply(&mut session, commands)?;
        assert_eq!(
            editing.curve(session.state()).ok_or("no curve")?.1,
            spec.default
        );
        assert_eq!(editing.reset(session.state()), []);
        Ok(())
    }
}
