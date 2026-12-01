//! The node dialog: the keyboard focus and slider drag shared by the mixer and effect dialogs,
//! and what each of their messages asks of the project (`docs/architecture/user-interface.md`
//! "Gestures", ADR-0089, ADR-0096, ADR-0107). It holds no session: [`NodeDialog::update`] reads
//! the project through a [`Context`] and returns [`Command`]s for `App` to carry out.

use audio_effects::{Control, Mode, parameter_name};
use std::collections::BTreeMap;

use project_model::{Edit, InstrumentCurve, NodeId, NodeKind, SampleZone, State};

use crate::curve_editing::{CurveEditing, CurvePress, SustainAt};
use crate::effect_panel;
use crate::mixer_strip::{MixerFocus, toggled};
use crate::node_parameters::{Live, NodeParameters, ParameterCatalog};

/// The open dialog's control with the keyboard focus: Tab and Shift-Tab move it, the arrow keys
/// adjust it, and Space or Enter press it (ADR-0089).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogFocus {
    /// A mixer dialog's control.
    Mixer(MixerFocus),
    /// An effect dialog's control, by index into its kind's parameters.
    Parameter(usize),
    /// An effect dialog's curve port button, by index into its kind's parameters; before its
    /// control in Tab order.
    Port(usize),
}

/// Something the user did in a mixer's or effect's dialog.
#[derive(Debug, Clone, PartialEq)]
pub enum DialogMessage {
    /// A parameter's slider moved: applied live, recorded on [`DialogMessage::Release`].
    Slide {
        /// The mixer or effect node.
        node: NodeId,
        /// The parameter's name, such as `"channel 1 gain"`.
        name: String,
        /// The value.
        value: f32,
    },
    /// The slider being dragged was released: record the value as one undo step.
    Release,
    /// Move the open dialog's keyboard focus to its next control (Tab).
    FocusNext,
    /// Move the open dialog's keyboard focus to its previous control (Shift-Tab).
    FocusPrevious,
    /// Adjust the focused control up (`1`) or down (`-1`) a step (the arrow keys).
    FocusAdjust(i32),
    /// Step the focused effect slider up (`1`) or down (`-1`), as
    /// [`DialogMessage::FocusAdjust`] does; other controls ignore it (the right and left arrows).
    FocusSlide(i32),
    /// Press the focused button or toggle (Space or Enter).
    FocusPress,
    /// Give the open dialog's keyboard focus to a control, or take it away: a press on a control
    /// or on the dialog's background.
    SetFocus(Option<DialogFocus>),
    /// Preset `preset` (`audio_effects::PRESETS`) was chosen for effect node `node`: every
    /// parameter takes the preset's value or its default, as one undo step.
    ApplyPreset {
        /// The effect node.
        node: NodeId,
        /// The preset's name.
        preset: &'static str,
    },
    /// A button or choice set a parameter: applied and recorded as one undo step.
    SetParameter {
        /// The mixer or effect node.
        node: NodeId,
        /// The parameter's name, such as `"channel 1 mode"`.
        name: String,
        /// The new value.
        value: f32,
    },
    /// A parameter's curve port button: give the open node's parameter of this name the lowest
    /// free curve port, or take its port away, as one undo step.
    TogglePort(String),
    /// A sampler's "Add sample…" (`kit` false) or "Add kit…" (`kit` true): ask for files,
    /// import them and add zones for them, as one undo step
    /// (`docs/architecture/node-dialogs.md` "Sampler zones").
    AddSamples {
        /// The sampler node.
        node: NodeId,
        /// Whether several files become a kit on consecutive keys.
        kit: bool,
    },
    /// A sampler zone's row changed: its keys, mode or choke group, as one undo step.
    SetZone {
        /// The sampler node.
        node: NodeId,
        /// The zone's index in the sampler's list.
        index: usize,
        /// The zone as changed.
        zone: SampleZone,
    },
    /// A sampler zone's remove button: take it out of the list, as one undo step.
    RemoveZone {
        /// The sampler node.
        node: NodeId,
        /// The zone's index in the sampler's list.
        index: usize,
    },
    /// An instrument's curve tile: show its curve of this name in the editor, in place of the
    /// parameters (`docs/architecture/node-dialogs.md` "Curve editor").
    OpenCurve(String),
    /// The curve editor's ×: back to the parameters.
    CloseCurve,
    /// The curve editor's "Reset": the curve goes back to its kind's default, as one undo step.
    ResetCurve,
    /// The curve editor's "Enable Sustain": the envelope holds at `Some` place, or nowhere, as
    /// one undo step.
    SetSustain(Option<SustainAt>),
    /// A press in the curve editor.
    CurvePress(CurvePress),
    /// The pointer, dragging from a curve editor press, is at `x` and `value`; `alt` links a
    /// dragged handle's opposite to turn with it.
    CurveMove {
        /// Where, on the curve's x axis.
        x: f64,
        /// Where, on its value axis.
        value: f32,
        /// The x within snap distance of `x`, lowest first, where a dragged sustain bar snaps to
        /// an anchor.
        near: (f64, f64),
        /// Whether ⌥ is held.
        alt: bool,
    },
    /// The curve editor's drag ended: record its shape as one undo step.
    CurveRelease,
    /// Delete or Backspace with the curve editor open: remove its selected anchor, as one undo
    /// step.
    RemoveCurveAnchor,
    /// A mixer channel's mute or solo button: set the channel to `mode`, or back to playing if it
    /// is already. Soloing a channel unsolos the mixer's others in the same undo step.
    ToggleMode {
        /// The mixer node.
        node: NodeId,
        /// The channel index, from 0.
        channel: usize,
        /// [`Mode::Mute`] or [`Mode::Solo`].
        mode: Mode,
    },
}

impl DialogMessage {
    /// Whether this is a key the dialog's focus takes: Tab, Shift-Tab, the arrows, Space or
    /// Enter.
    pub(crate) fn is_key(&self) -> bool {
        matches!(
            self,
            DialogMessage::FocusNext
                | DialogMessage::FocusPrevious
                | DialogMessage::FocusAdjust(_)
                | DialogMessage::FocusSlide(_)
                | DialogMessage::FocusPress
        )
    }

    /// Whether this only moves or uses the keyboard focus, leaving the status line and the open
    /// menu alone: a focus key, or a press that gives or takes the focus.
    pub(crate) fn is_focus_key(&self) -> bool {
        self.is_key() || matches!(self, DialogMessage::SetFocus(_))
    }
}

/// What the dialog asks `App` to do; `App` owns the session, the bridge and the status line.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Command {
    /// Apply this edit as one undo step.
    Edit(Edit),
    /// Set the running graph's parameter, unrecorded: a slider being dragged.
    SetLive {
        /// The mixer or effect node.
        node: NodeId,
        /// The parameter's name.
        name: String,
        /// The value.
        value: f32,
    },
    /// Hand instrument `node` these curves, unrecorded: a curve being dragged.
    DrawLive {
        /// The instrument node.
        node: NodeId,
        /// Its curves, the dragged one at its live shape.
        curves: BTreeMap<String, InstrumentCurve>,
    },
    /// Show this on the status line.
    Status(String),
    /// Change this mixer's channel count by this many, within its allowed range, as one step.
    StepChannels(NodeId, i32),
    /// Record what was typed in the node dialog's field: the focus left a mixer's "Channels".
    CommitNodeText,
    /// Ask for sample files, import them and add zones for them to sampler `node`.
    ImportSamples {
        /// The sampler node.
        node: NodeId,
        /// Whether several files become a kit on consecutive keys.
        kit: bool,
    },
    /// Assign node `node`'s parameter `name` a curve port, or take its port away, as one step.
    TogglePort {
        /// The mixer or effect node.
        node: NodeId,
        /// The parameter's name.
        name: String,
    },
}

/// What [`NodeDialog::update`] reads from the rest of the interface.
pub(crate) struct Context<'a> {
    /// The parameters of every mixer and built-in effect.
    pub catalog: &'a ParameterCatalog,
    /// The project.
    pub state: &'a State,
    /// Whether playback is running.
    pub playing: bool,
    /// The selected node: the one whose dialog is open, if any.
    pub open: Option<NodeId>,
    /// The playhead's timeline frame, where a wired curve is read.
    pub playhead: u64,
}

/// The open node dialog's keyboard focus and the slider being dragged.
#[derive(Debug, Default)]
pub(crate) struct NodeDialog {
    /// The open dialog's control with the keyboard focus.
    focus: Option<DialogFocus>,
    /// The parameter being dragged, applied live and not yet recorded.
    live: Option<Live>,
    /// The instrument curve the editor shows in place of the parameters, if any.
    curve: Option<CurveEditing>,
}

/// The edit replacing sampler `node`'s zones with what `change` makes of them; nothing if
/// `change` returns false (no change) or `node` is not an instrument.
fn edit_zones(
    cx: &Context<'_>,
    node: NodeId,
    change: impl FnOnce(&mut Vec<SampleZone>) -> bool,
) -> Vec<Command> {
    let Some(NodeKind::Instrument { zones, .. }) = cx.state.node(node).map(|n| &n.kind) else {
        return Vec::new();
    };
    let mut zones = zones.clone();
    if !change(&mut zones) {
        return Vec::new();
    }
    vec![Command::Edit(Edit::SetZones { node, zones })]
}

impl NodeDialog {
    /// Handles `message` against the project as `cx` shows it, returning what `App` must do.
    pub(crate) fn update(&mut self, message: DialogMessage, cx: &Context<'_>) -> Vec<Command> {
        match message {
            DialogMessage::Slide { node, name, value } => {
                if let Some(refusal) = self.refusal(cx, node, &name) {
                    return vec![refusal];
                }
                // A slider a curve drives follows the curve and takes no drags; nor does a
                // disabled one.
                if self.is_driven(cx, node, &name) || self.is_disabled(cx, node, &name) {
                    return Vec::new();
                }
                self.live = Some(Live {
                    node,
                    name: name.clone(),
                    value,
                });
                vec![Command::SetLive { node, name, value }]
            }
            DialogMessage::Release => self
                .live
                .take()
                .map(|live| set_parameter(live.node, live.name, live.value))
                .into_iter()
                .collect(),
            DialogMessage::SetParameter { node, name, value } => {
                self.set_parameter(cx, node, name, value)
            }
            DialogMessage::ApplyPreset { node, preset } => self.apply_preset(cx, node, preset),
            DialogMessage::TogglePort(name) => match open_node(cx) {
                Some(node) => vec![Command::TogglePort { node, name }],
                None => Vec::new(),
            },
            DialogMessage::ToggleMode {
                node,
                channel,
                mode,
            } => self.toggle_mode(cx, node, channel, mode),
            DialogMessage::AddSamples { node, kit } => vec![Command::ImportSamples { node, kit }],
            DialogMessage::OpenCurve(name) => {
                let mut commands = self.close_curve();
                if let Some(node) = open_node(cx) {
                    self.curve = CurveEditing::open(cx.state, node, name);
                    commands.extend(self.set_focus(None));
                }
                commands
            }
            DialogMessage::CloseCurve => self.close_curve(),
            DialogMessage::ResetCurve => match self.editing(cx) {
                Some(editing) => editing.reset(cx.state),
                None => Vec::new(),
            },
            DialogMessage::SetSustain(at) => match self.editing(cx) {
                Some(editing) => editing.set_sustain(cx.state, at),
                None => Vec::new(),
            },
            DialogMessage::CurvePress(press) => match self.editing(cx) {
                Some(editing) => editing.press(cx.state, &press),
                None => Vec::new(),
            },
            DialogMessage::CurveMove {
                x,
                value,
                near,
                alt,
            } => match self.editing(cx) {
                Some(editing) => editing.drag_to(cx.state, x, value, near, alt),
                None => Vec::new(),
            },
            DialogMessage::CurveRelease => match self.curve.as_mut() {
                Some(editing) => editing.release(),
                None => Vec::new(),
            },
            DialogMessage::RemoveCurveAnchor => match self.editing(cx) {
                Some(editing) => editing.remove_selected(cx.state),
                None => Vec::new(),
            },
            DialogMessage::SetZone { node, index, zone } => {
                edit_zones(cx, node, |zones| match zones.get_mut(index) {
                    Some(old) if *old != zone => {
                        *old = zone;
                        true
                    }
                    _ => false,
                })
            }
            DialogMessage::RemoveZone { node, index } => edit_zones(cx, node, |zones| {
                (index < zones.len()).then(|| zones.remove(index)).is_some()
            }),
            DialogMessage::FocusNext | DialogMessage::FocusPrevious => {
                let forward = matches!(message, DialogMessage::FocusNext);
                match effect_panel::moved(self.focus, &self.tab_order(cx), forward) {
                    Some(next) => self.set_focus(Some(next)),
                    None => Vec::new(),
                }
            }
            DialogMessage::SetFocus(focus) => {
                let open = match focus {
                    None => true,
                    Some(DialogFocus::Mixer(_)) => mixer(cx).is_some(),
                    Some(DialogFocus::Parameter(_) | DialogFocus::Port(_)) => {
                        self.effect(cx).is_some()
                    }
                };
                if open {
                    self.set_focus(focus)
                } else {
                    Vec::new()
                }
            }
            DialogMessage::FocusSlide(delta) => {
                let slider =
                    self.effect(cx)
                        .zip(self.effect_focus())
                        .is_some_and(|(parameters, index)| {
                            parameters
                                .infos()
                                .get(index)
                                .is_some_and(|i| effect_panel::is_slider(&i.scale))
                        });
                if slider {
                    self.adjust_parameter_focus(cx, delta)
                } else {
                    Vec::new()
                }
            }
            DialogMessage::FocusAdjust(delta) => {
                if mixer(cx).is_some() {
                    self.adjust_mixer_focus(cx, delta)
                } else {
                    self.adjust_parameter_focus(cx, delta)
                }
            }
            DialogMessage::FocusPress => {
                if let Some(DialogFocus::Port(index)) = self.focus {
                    let name = self
                        .effect(cx)
                        .and_then(|p| Some(p.infos().get(index)?.name.clone()));
                    return match (open_node(cx), name) {
                        (Some(node), Some(name)) => vec![Command::TogglePort { node, name }],
                        _ => Vec::new(),
                    };
                }
                if self.effect(cx).is_some() {
                    return self.press_parameter_focus(cx);
                }
                let Some((node, _)) = mixer(cx) else {
                    return Vec::new();
                };
                if let Some((control, ch)) = self.mixer_focus().and_then(MixerFocus::port) {
                    let name = parameter_name(ch, control);
                    return vec![Command::TogglePort { node, name }];
                }
                let (channel, mode) = match self.mixer_focus() {
                    Some(MixerFocus::Mute(ch)) => (ch, Mode::Mute),
                    Some(MixerFocus::Solo(ch)) => (ch, Mode::Solo),
                    _ => return Vec::new(),
                };
                self.toggle_mode(cx, node, channel, mode)
            }
        }
    }

    /// The open dialog's control with the keyboard focus, if any.
    pub(crate) fn focus(&self) -> Option<DialogFocus> {
        self.focus
    }

    /// The mixer dialog control with the keyboard focus, if any.
    pub(crate) fn mixer_focus(&self) -> Option<MixerFocus> {
        match self.focus {
            Some(DialogFocus::Mixer(focus)) => Some(focus),
            _ => None,
        }
    }

    /// The effect dialog control with the keyboard focus, if any, by index into its kind's
    /// parameters.
    pub(crate) fn effect_focus(&self) -> Option<usize> {
        match self.focus {
            Some(DialogFocus::Parameter(index)) => Some(index),
            _ => None,
        }
    }

    /// The parameter being dragged, if any.
    pub(crate) fn live(&self) -> Option<&Live> {
        self.live.as_ref()
    }

    /// Takes the keyboard focus away and closes the curve editor, without recording a field or
    /// a drag: another node, or none, was selected.
    pub(crate) fn close(&mut self) {
        self.focus = None;
        self.curve = None;
    }

    /// The curve editor, if it is open on the open node.
    pub(crate) fn curve_editing(&self, open: Option<NodeId>) -> Option<&CurveEditing> {
        self.curve.as_ref().filter(|c| Some(c.node()) == open)
    }

    /// The curve editor, if it is open on the open node, to change.
    fn editing(&mut self, cx: &Context<'_>) -> Option<&mut CurveEditing> {
        let open = open_node(cx);
        self.curve.as_mut().filter(|c| Some(c.node()) == open)
    }

    /// Closes the curve editor, recording a drag under way.
    fn close_curve(&mut self) -> Vec<Command> {
        self.curve
            .take()
            .map(|mut editing| editing.release())
            .unwrap_or_default()
    }

    /// Gives the keyboard focus to the open mixer's "Channels" field: it is being typed in.
    pub(crate) fn focus_channels(&mut self) {
        self.focus = Some(DialogFocus::Mixer(MixerFocus::Channels));
    }

    /// The open dialog's controls in Tab order: a mixer's or effect's controls; empty with no
    /// dialog open or no controls.
    fn tab_order(&self, cx: &Context<'_>) -> Vec<DialogFocus> {
        let open = open_node(cx);
        // The curve editor hides the controls.
        if open.is_none() || self.curve_editing(open).is_some() {
            return Vec::new();
        }
        if let Some((_, channels)) = mixer(cx) {
            MixerFocus::order(channels)
                .map(DialogFocus::Mixer)
                .collect()
        } else if let Some(parameters) = self.effect(cx) {
            // Each automatable control's port button comes just before it.
            let infos = parameters.infos();
            parameters
                .shown_order()
                .into_iter()
                .flat_map(|i| {
                    let port = infos[i].is_automatable().then_some(DialogFocus::Port(i));
                    port.into_iter().chain([DialogFocus::Parameter(i)])
                })
                .collect()
        } else {
            Vec::new()
        }
    }

    /// Node `node`'s parameters as its dialog shows them, with the slider being dragged.
    fn parameters<'a>(&'a self, cx: &Context<'a>, node: NodeId) -> Option<NodeParameters<'a>> {
        cx.catalog
            .view(cx.state, node, self.live.as_ref(), cx.playing, cx.playhead)
    }

    /// Whether a curve wired to its port drives node `node`'s parameter `name`.
    fn is_driven(&self, cx: &Context<'_>, node: NodeId, name: &str) -> bool {
        self.parameters(cx, node).is_some_and(|p| p.is_driven(name))
    }

    /// Whether node `node`'s parameter `name` has a disabled control
    /// ([`NodeParameters::is_disabled`]).
    fn is_disabled(&self, cx: &Context<'_>, node: NodeId, name: &str) -> bool {
        self.parameters(cx, node)
            .is_some_and(|p| p.is_disabled(name))
    }

    /// The open node's parameters, if it is a built-in effect this build knows.
    fn effect<'a>(&'a self, cx: &Context<'a>) -> Option<NodeParameters<'a>> {
        self.parameters(cx, cx.open?).filter(|p| p.kind().is_some())
    }

    /// The status-line refusal of a change to node `node`'s parameter `name`, if it is
    /// stopped-only and playback is running (ADR-0088).
    fn refusal(&self, cx: &Context<'_>, node: NodeId, name: &str) -> Option<Command> {
        self.parameters(cx, node)
            .is_some_and(|p| p.refuses(name))
            .then(|| Command::Status(format!("Pause or stop playback to change the {name}.")))
    }

    /// Sets node `node`'s parameter `name` to `value` as one undo step, unless refused; nothing
    /// while a curve drives it.
    fn set_parameter(
        &self,
        cx: &Context<'_>,
        node: NodeId,
        name: String,
        value: f32,
    ) -> Vec<Command> {
        if self.is_driven(cx, node, &name) || self.is_disabled(cx, node, &name) {
            return Vec::new();
        }
        let command = self
            .refusal(cx, node, &name)
            .unwrap_or_else(|| set_parameter(node, name, value));
        vec![command]
    }

    /// Moves the keyboard focus to `focus`; leaving a mixer's "Channels" field records what was
    /// typed in it.
    fn set_focus(&mut self, focus: Option<DialogFocus>) -> Vec<Command> {
        let channels = Some(DialogFocus::Mixer(MixerFocus::Channels));
        let leaving = self.focus == channels && focus != self.focus;
        self.focus = focus;
        if leaving {
            vec![Command::CommitNodeText]
        } else {
            Vec::new()
        }
    }

    /// Steps the focused effect control by `delta` presses, as one undo step
    /// ([`NodeParameters::stepped`]).
    fn adjust_parameter_focus(&self, cx: &Context<'_>, delta: i32) -> Vec<Command> {
        let Some(index) = self.effect_focus() else {
            return Vec::new();
        };
        let edit = self
            .effect(cx)
            .and_then(|p| Some((p.node(), p.stepped(index, delta)?)));
        match edit {
            Some((node, (name, value))) => self.set_parameter(cx, node, name, value),
            None => Vec::new(),
        }
    }

    /// Flips the focused effect control if it is a toggle, as one undo step.
    fn press_parameter_focus(&self, cx: &Context<'_>) -> Vec<Command> {
        let Some(index) = self.effect_focus() else {
            return Vec::new();
        };
        let edit = self
            .effect(cx)
            .and_then(|p| Some((p.node(), p.pressed(index)?)));
        match edit {
            Some((node, (name, value))) => self.set_parameter(cx, node, name, value),
            None => Vec::new(),
        }
    }

    /// Adjusts the focused mixer control by `delta` steps, each recorded as one undo step: the
    /// channel count by one, gain and pan by their parameters' steps
    /// ([`NodeParameters::stepped_named`]). Pan is drawn reversed, so up moves it left.
    fn adjust_mixer_focus(&self, cx: &Context<'_>, delta: i32) -> Vec<Command> {
        let (Some((node, _)), Some(focus)) = (mixer(cx), self.mixer_focus()) else {
            return Vec::new();
        };
        if focus == MixerFocus::Channels {
            return vec![Command::StepChannels(node, delta)];
        }
        let Some((control, ch)) = focus.slider() else {
            return Vec::new();
        };
        let delta = if control == Control::Pan {
            -delta
        } else {
            delta
        };
        let name = parameter_name(ch, control);
        let Some(value) = self
            .parameters(cx, node)
            .and_then(|p| p.stepped_named(&name, delta))
        else {
            return Vec::new();
        };
        self.set_parameter(cx, node, name, value)
    }

    /// Sets mixer `node`'s channel `channel` to `mode`, or back to playing if it is already, as
    /// one undo step; soloing it unsolos the mixer's other channels in the same step.
    fn toggle_mode(
        &self,
        cx: &Context<'_>,
        node: NodeId,
        channel: usize,
        mode: Mode,
    ) -> Vec<Command> {
        let Some(channels) = channel_count(cx.state, node) else {
            return Vec::new();
        };
        let parameters = self.parameters(cx, node);
        let mode_of = |ch: usize| {
            let name = parameter_name(ch, Control::Mode);
            Mode::from_value(parameters.map_or(0.0, |p| p.value(&name)))
        };
        let set = |ch: usize, mode: Mode| Edit::SetParameter {
            node,
            name: parameter_name(ch, Control::Mode),
            value: Some(mode.value()),
        };
        let wanted = toggled(mode_of(channel), mode);
        let mut edits = vec![set(channel, wanted)];
        if wanted == Mode::Solo {
            edits.extend(
                (0..channels)
                    .filter(|&ch| ch != channel && mode_of(ch) == Mode::Solo)
                    .map(|ch| set(ch, Mode::Play)),
            );
        }
        let edit = match edits.len() {
            1 => edits.remove(0),
            _ => Edit::Batch(edits),
        };
        vec![Command::Edit(edit)]
    }

    /// Sets every parameter of effect node `node` to preset `name`'s value or its default, as
    /// one undo step. Refused while playing if it would change a stopped-only value; ignored if
    /// the preset is for another kind.
    fn apply_preset(&self, cx: &Context<'_>, node: NodeId, name: &str) -> Vec<Command> {
        let Some(preset) = audio_effects::preset(name) else {
            return Vec::new();
        };
        let Some(edits) = self.parameters(cx, node).map(|p| p.preset_edits(preset)) else {
            return Vec::new();
        };
        match edits {
            Err(refusal) => vec![Command::Status(refusal)],
            Ok(edits) if edits.is_empty() => Vec::new(),
            Ok(edits) => vec![Command::Edit(Edit::Batch(edits))],
        }
    }
}

/// The edit that sets node `node`'s parameter `name` to `value`.
fn set_parameter(node: NodeId, name: String, value: f32) -> Command {
    Command::Edit(Edit::SetParameter {
        node,
        name,
        value: Some(value),
    })
}

/// The open node, if it exists.
fn open_node(cx: &Context<'_>) -> Option<NodeId> {
    cx.open.filter(|&node| cx.state.node(node).is_some())
}

/// The open node and its channel count, if it is a mixer.
fn mixer(cx: &Context<'_>) -> Option<(NodeId, usize)> {
    let node = cx.open?;
    channel_count(cx.state, node).map(|channels| (node, channels))
}

/// Mixer `node`'s channel count; `None` if it is not a mixer.
fn channel_count(state: &State, node: NodeId) -> Option<usize> {
    match state.node(node)?.kind {
        NodeKind::Mixer { channels, .. } => Some(channels),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use project_model::Session;

    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    /// A session, the catalog, and the dialog of one node, with whether playback is running.
    struct Fixture {
        session: Session,
        catalog: ParameterCatalog,
        dialog: NodeDialog,
        node: NodeId,
        playing: bool,
    }

    impl Fixture {
        /// A dialog open on a new effect of `kind`.
        fn effect(kind: &str) -> Result<Fixture, Box<dyn std::error::Error>> {
            Fixture::new(NodeKind::Effect {
                kind: kind.to_owned(),
                parameters: BTreeMap::new(),
            })
        }

        /// A dialog open on a new mixer of `channels` channels.
        fn mixer(channels: usize) -> Result<Fixture, Box<dyn std::error::Error>> {
            Fixture::new(NodeKind::Mixer {
                channels,
                parameters: BTreeMap::new(),
            })
        }

        fn new(kind: NodeKind) -> Result<Fixture, Box<dyn std::error::Error>> {
            let mut session = Session::new();
            let node = session.add_node(kind)?;
            Ok(Fixture {
                session,
                catalog: ParameterCatalog::new(),
                dialog: NodeDialog::default(),
                node,
                playing: false,
            })
        }

        /// Sends `message`, returning the commands it gave.
        fn send(&mut self, message: DialogMessage) -> Vec<Command> {
            let cx = Context {
                catalog: &self.catalog,
                state: self.session.state(),
                playing: self.playing,
                open: Some(self.node),
                playhead: 0,
            };
            self.dialog.update(message, &cx)
        }

        /// Sends `message` and applies the edits it gave to the session, returning the commands.
        fn apply(&mut self, message: DialogMessage) -> Result<Vec<Command>, project_model::Error> {
            let commands = self.send(message);
            for command in &commands {
                if let Command::Edit(edit) = command {
                    self.session.apply(edit.clone())?;
                }
            }
            Ok(commands)
        }

        /// Parameter `name`'s value as shown.
        fn value(&self, name: &str) -> f32 {
            self.catalog
                .view(
                    self.session.state(),
                    self.node,
                    self.dialog.live(),
                    self.playing,
                    0,
                )
                .map_or(f32::NAN, |p| p.value(name))
        }

        /// The focus on parameter `name`'s curve port button.
        fn port(&self, name: &str) -> Result<DialogFocus, Box<dyn std::error::Error>> {
            match self.on(name)? {
                DialogFocus::Parameter(index) => Ok(DialogFocus::Port(index)),
                other => Err(format!("unexpected focus {other:?}").into()),
            }
        }

        /// The focus on parameter `name`.
        fn on(&self, name: &str) -> Result<DialogFocus, Box<dyn std::error::Error>> {
            let view = self
                .catalog
                .view(self.session.state(), self.node, None, false, 0)
                .ok_or("no parameters")?;
            let index = view
                .infos()
                .iter()
                .position(|i| i.name == name)
                .ok_or_else(|| format!("no parameter {name}"))?;
            Ok(DialogFocus::Parameter(index))
        }
    }

    fn edit(node: NodeId, name: &str, value: f32) -> Command {
        set_parameter(node, name.to_owned(), value)
    }

    #[test]
    fn test_update_tab_visits_effect_controls_in_order_and_wraps() -> TestResult {
        let mut f = Fixture::effect("parametric-eq")?;
        // All grouped: the high-pass stage, each band, then the low-pass stage, as declared.
        assert_eq!(f.send(DialogMessage::FocusNext), []);
        assert_eq!(f.dialog.focus(), Some(f.on("high-pass enabled")?));
        assert_eq!(f.dialog.mixer_focus(), None);
        // Each automatable control's port button comes just before it; the toggles, the order
        // and the band type have none.
        f.send(DialogMessage::FocusNext);
        assert_eq!(f.dialog.focus(), Some(f.port("high-pass cutoff")?));
        f.send(DialogMessage::FocusNext);
        assert_eq!(f.dialog.focus(), Some(f.on("high-pass cutoff")?));
        for _ in 0..7 {
            f.send(DialogMessage::FocusNext);
        }
        assert_eq!(f.dialog.focus(), Some(f.on("band 1 gain")?));
        f.send(DialogMessage::FocusPrevious);
        assert_eq!(f.dialog.focus(), Some(f.port("band 1 gain")?));
        f.send(DialogMessage::FocusPrevious);
        assert_eq!(f.dialog.focus(), Some(f.on("band 1 frequency")?));
        // Shift-Tab from the first control wraps to the last, and Tab back.
        f.send(DialogMessage::SetFocus(Some(f.on("high-pass enabled")?)));
        f.send(DialogMessage::FocusPrevious);
        assert_eq!(f.dialog.focus(), Some(f.on("low-pass order")?));
        f.send(DialogMessage::FocusNext);
        assert_eq!(f.dialog.focus(), Some(f.on("high-pass enabled")?));
        Ok(())
    }

    #[test]
    fn test_update_tab_walks_the_synth_row_by_row() -> TestResult {
        let mut f = Fixture::new(NodeKind::Instrument {
            kind: "synth".to_owned(),
            parameters: BTreeMap::new(),
            zones: Vec::new(),
            curves: Default::default(),
        })?;
        let infos = f
            .catalog
            .view(f.session.state(), f.node, None, false, 0)
            .ok_or("no parameters")?
            .infos()
            .to_vec();
        // Each group as Tab first reaches one of its controls, until it wraps to the first.
        let mut groups: Vec<String> = Vec::new();
        let mut first = None;
        for _ in 0..4 * infos.len() {
            f.send(DialogMessage::FocusNext);
            let focus = f.dialog.focus();
            if first.is_none() {
                first = focus;
            } else if focus == first {
                break;
            }
            if let Some(DialogFocus::Parameter(i)) = focus {
                let group = &infos[i].group;
                if groups.last() != Some(group) {
                    groups.push(group.clone());
                }
            }
        }
        let expected = [
            "",
            "oscillator 1",
            "oscillator 2",
            "filter",
            // The filter envelopes are drawn curves, with no parameter to focus.
            "amp envelope",
            "lfo",
            "noise",
            "noise filter",
            "noise amp envelope",
            "noise lfo",
        ];
        assert_eq!(groups, expected);
        Ok(())
    }

    #[test]
    fn test_update_curve_editor_hides_the_controls_and_records_a_drag_once() -> TestResult {
        let mut f = Fixture::new(NodeKind::Instrument {
            kind: "synth".to_owned(),
            parameters: BTreeMap::new(),
            zones: Vec::new(),
            curves: Default::default(),
        })?;
        f.send(DialogMessage::FocusNext);
        assert!(f.dialog.focus().is_some());
        // Another kind's curve opens nothing.
        f.send(DialogMessage::OpenCurve("op 1 envelope".to_owned()));
        assert!(f.dialog.curve_editing(Some(f.node)).is_none());
        f.send(DialogMessage::OpenCurve("amp envelope".to_owned()));
        assert!(f.dialog.curve_editing(Some(f.node)).is_some());
        // The editor takes the focus from the controls it hides, and Tab finds none.
        assert_eq!(f.dialog.focus(), None);
        f.send(DialogMessage::FocusNext);
        assert_eq!(f.dialog.focus(), None);
        // A drag of the last anchor plays live, and the × records it as one edit.
        let (_, curve) = f
            .dialog
            .curve_editing(Some(f.node))
            .and_then(|e| e.curve(f.session.state()))
            .ok_or("no curve")?;
        let last = curve.anchors.len() - 1;
        let at = curve.anchors[last];
        f.send(DialogMessage::CurvePress(CurvePress {
            x: at.x,
            value: at.value,
            hit: Some(crate::curve_lane::Grab::Anchor(last)),
            scale: (100.0, 2.0),
            extent: 1.0,
            sustain: false,
        }));
        let live = f.send(DialogMessage::CurveMove {
            x: at.x + 0.2,
            value: at.value,
            near: (at.x + 0.2, at.x + 0.2),
            alt: false,
        });
        assert!(matches!(live.as_slice(), [Command::DrawLive { .. }]));
        let recorded = f.apply(DialogMessage::CloseCurve)?;
        assert!(matches!(
            recorded.as_slice(),
            [Command::Edit(Edit::SetInstrumentCurve { .. })]
        ));
        assert!(f.dialog.curve_editing(Some(f.node)).is_none());
        assert_eq!(f.send(DialogMessage::CurveRelease), []);
        // Closing the dialog closes the editor.
        f.send(DialogMessage::OpenCurve("amp envelope".to_owned()));
        f.dialog.close();
        assert!(f.dialog.curve_editing(Some(f.node)).is_none());
        Ok(())
    }

    #[test]
    fn test_update_nothing_focuses_without_an_open_dialog() -> TestResult {
        let mut f = Fixture::effect("parametric-eq")?;
        let cx = Context {
            catalog: &f.catalog,
            state: f.session.state(),
            playing: false,
            open: None,
            playhead: 0,
        };
        assert_eq!(f.dialog.update(DialogMessage::FocusNext, &cx), []);
        assert_eq!(f.dialog.focus(), None);
        // A mixer's focus is not taken while an effect's dialog is open.
        f.send(DialogMessage::SetFocus(Some(DialogFocus::Mixer(
            MixerFocus::Channels,
        ))));
        assert_eq!(f.dialog.focus(), None);
        Ok(())
    }

    #[test]
    fn test_update_arrows_step_sliders() -> TestResult {
        let mut f = Fixture::effect("parametric-eq")?;
        let node = f.node;
        // A linear slider moves 1 % of its range a press, each an undo step.
        f.send(DialogMessage::SetFocus(Some(f.on("band 1 gain")?)));
        assert_eq!(
            f.apply(DialogMessage::FocusAdjust(1))?,
            [edit(node, "band 1 gain", 0.48)]
        );
        f.apply(DialogMessage::FocusAdjust(1))?;
        assert!((f.value("band 1 gain") - 0.96).abs() < 1e-5);
        // Right and left step a slider too.
        f.apply(DialogMessage::FocusSlide(-1))?;
        assert!((f.value("band 1 gain") - 0.48).abs() < 1e-5);
        // A logarithmic slider moves 1 % of its logarithm's range.
        f.send(DialogMessage::SetFocus(Some(f.on("band 1 frequency")?)));
        f.apply(DialogMessage::FocusAdjust(-1))?;
        let step = (20_000.0_f32.ln() - 20.0_f32.ln()) / 100.0;
        let expected = (100.0_f32.ln() - step).exp();
        assert!((f.value("band 1 frequency") - expected).abs() < 1e-2);
        Ok(())
    }

    #[test]
    fn test_update_arrows_step_choices_and_integers() -> TestResult {
        let mut f = Fixture::effect("parametric-eq")?;
        // Band 1's type: a choice of four, one option a press and held at the ends.
        f.send(DialogMessage::SetFocus(Some(f.on("band 1 type")?)));
        f.apply(DialogMessage::FocusAdjust(-1))?;
        assert_eq!(f.value("band 1 type"), 0.0);
        for _ in 0..5 {
            f.apply(DialogMessage::FocusAdjust(1))?;
        }
        assert_eq!(f.value("band 1 type"), 3.0);
        // Right and left leave a choice alone.
        assert_eq!(f.send(DialogMessage::FocusSlide(-1)), []);
        // The high-pass order: an integer, from 2 by one a press, held at 1.
        f.send(DialogMessage::SetFocus(Some(f.on("high-pass order")?)));
        f.apply(DialogMessage::FocusAdjust(1))?;
        assert_eq!(f.value("high-pass order"), 3.0);
        for _ in 0..4 {
            f.apply(DialogMessage::FocusAdjust(-1))?;
        }
        assert_eq!(f.value("high-pass order"), 1.0);
        // An integer is a slider: right steps it.
        f.apply(DialogMessage::FocusSlide(1))?;
        assert_eq!(f.value("high-pass order"), 2.0);
        Ok(())
    }

    #[test]
    fn test_update_press_flips_a_toggle_and_leaves_a_slider() -> TestResult {
        let mut f = Fixture::effect("parametric-eq")?;
        let node = f.node;
        f.send(DialogMessage::SetFocus(Some(f.on("high-pass enabled")?)));
        assert_eq!(
            f.apply(DialogMessage::FocusPress)?,
            [edit(node, "high-pass enabled", 1.0)]
        );
        assert_eq!(f.value("high-pass enabled"), 1.0);
        f.send(DialogMessage::SetFocus(Some(f.on("band 1 gain")?)));
        assert_eq!(f.send(DialogMessage::FocusPress), []);
        Ok(())
    }

    #[test]
    fn test_update_slide_is_live_and_release_records_one_edit() -> TestResult {
        let mut f = Fixture::effect("parametric-eq")?;
        let node = f.node;
        for value in [1.0, 4.5] {
            let commands = f.send(DialogMessage::Slide {
                node,
                name: "band 2 gain".to_owned(),
                value,
            });
            let live = Command::SetLive {
                node,
                name: "band 2 gain".to_owned(),
                value,
            };
            assert_eq!(commands, [live]);
        }
        assert_eq!(f.value("band 2 gain"), 4.5);
        assert_eq!(
            f.send(DialogMessage::Release),
            [edit(node, "band 2 gain", 4.5)]
        );
        assert_eq!(f.dialog.live(), None);
        assert_eq!(f.send(DialogMessage::Release), []);
        Ok(())
    }

    #[test]
    fn test_update_stopped_only_changes_refused_while_playing() -> TestResult {
        let mut f = Fixture::effect("parametric-eq")?;
        let node = f.node;
        f.playing = true;
        let refused = [Command::Status(
            "Pause or stop playback to change the high-pass order.".to_owned(),
        )];
        let slide = DialogMessage::Slide {
            node,
            name: "high-pass order".to_owned(),
            value: 4.0,
        };
        assert_eq!(f.send(slide), refused);
        assert_eq!(f.dialog.live(), None);
        let set = DialogMessage::SetParameter {
            node,
            name: "high-pass order".to_owned(),
            value: 4.0,
        };
        assert_eq!(f.send(set.clone()), refused);
        // The cutoff may move while playing.
        let cutoff = DialogMessage::SetParameter {
            node,
            name: "high-pass cutoff".to_owned(),
            value: 120.0,
        };
        assert_eq!(f.send(cutoff), [edit(node, "high-pass cutoff", 120.0)]);
        f.playing = false;
        assert_eq!(f.send(set), [edit(node, "high-pass order", 4.0)]);
        Ok(())
    }

    #[test]
    fn test_update_preset_is_one_batch_and_another_kinds_is_ignored() -> TestResult {
        let mut f = Fixture::effect("parametric-eq")?;
        let node = f.node;
        let compressor = DialogMessage::ApplyPreset {
            node,
            preset: "Compressor",
        };
        assert_eq!(f.send(compressor.clone()), []);
        let mut f = Fixture::effect("dynamics")?;
        let node = f.node;
        let limiter = DialogMessage::ApplyPreset {
            node,
            preset: "Limiter",
        };
        assert!(matches!(
            &f.send(limiter.clone())[..],
            [Command::Edit(Edit::Batch(_))]
        ));
        // While playing, a preset that would change a stopped-only value is refused.
        f.playing = true;
        assert!(matches!(&f.send(limiter)[..], [Command::Status(_)]));
        Ok(())
    }

    #[test]
    fn test_update_tab_runs_down_a_strip_then_across() -> TestResult {
        let mut f = Fixture::mixer(2)?;
        f.send(DialogMessage::FocusNext);
        assert_eq!(f.dialog.mixer_focus(), Some(MixerFocus::Channels));
        assert_eq!(f.dialog.effect_focus(), None);
        // Up on the field asks for another channel.
        assert_eq!(
            f.send(DialogMessage::FocusAdjust(1)),
            [Command::StepChannels(f.node, 1)]
        );
        // Leaving the field records what was typed.
        assert_eq!(f.send(DialogMessage::FocusNext), [Command::CommitNodeText]);
        let order = [
            MixerFocus::Mute(0),
            MixerFocus::Solo(0),
            MixerFocus::GainPort(0),
            MixerFocus::Gain(0),
            MixerFocus::PanPort(0),
            MixerFocus::Pan(0),
            MixerFocus::Mute(1),
        ];
        assert_eq!(f.dialog.mixer_focus(), Some(order[0]));
        for focus in &order[1..] {
            assert_eq!(f.send(DialogMessage::FocusNext), []);
            assert_eq!(f.dialog.mixer_focus(), Some(*focus));
        }
        f.send(DialogMessage::FocusPrevious);
        assert_eq!(f.dialog.mixer_focus(), Some(MixerFocus::Pan(0)));
        // Past the last channel's pan comes the field again.
        f.send(DialogMessage::SetFocus(Some(DialogFocus::Mixer(
            MixerFocus::Pan(1),
        ))));
        f.send(DialogMessage::FocusNext);
        assert_eq!(f.dialog.mixer_focus(), Some(MixerFocus::Channels));
        // Clicking away from the field records it too; elsewhere it does not.
        f.dialog.focus_channels();
        assert_eq!(
            f.send(DialogMessage::SetFocus(None)),
            [Command::CommitNodeText]
        );
        assert_eq!(f.send(DialogMessage::SetFocus(None)), []);
        Ok(())
    }

    #[test]
    fn test_update_arrows_step_mixer_gain_and_pan() -> TestResult {
        let mut f = Fixture::mixer(1)?;
        let node = f.node;
        f.send(DialogMessage::SetFocus(Some(DialogFocus::Mixer(
            MixerFocus::Gain(0),
        ))));
        f.apply(DialogMessage::FocusAdjust(1))?;
        f.apply(DialogMessage::FocusAdjust(1))?;
        assert_eq!(f.value("channel 1 gain"), 2.0);
        // Up on pan moves it left.
        f.send(DialogMessage::SetFocus(Some(DialogFocus::Mixer(
            MixerFocus::Pan(0),
        ))));
        assert_eq!(
            f.send(DialogMessage::FocusAdjust(1)),
            [edit(node, "channel 1 pan", -0.01)]
        );
        // Arrows leave mute alone.
        f.send(DialogMessage::SetFocus(Some(DialogFocus::Mixer(
            MixerFocus::Mute(0),
        ))));
        assert_eq!(f.send(DialogMessage::FocusAdjust(1)), []);
        Ok(())
    }

    #[test]
    fn test_update_solo_unsolos_the_others_in_one_batch() -> TestResult {
        let mut f = Fixture::mixer(3)?;
        let node = f.node;
        let toggle = |channel, mode| DialogMessage::ToggleMode {
            node,
            channel,
            mode,
        };
        f.apply(toggle(0, Mode::Solo))?;
        f.apply(toggle(2, Mode::Mute))?;
        let mode = |ch: usize| Edit::SetParameter {
            node,
            name: parameter_name(ch, Control::Mode),
            value: Some(if ch == 1 {
                Mode::Solo.value()
            } else {
                Mode::Play.value()
            }),
        };
        assert_eq!(
            f.apply(toggle(1, Mode::Solo))?,
            [Command::Edit(Edit::Batch(vec![mode(1), mode(0)]))]
        );
        // A focused mute button toggles on a press; the mute is left alone by the solo.
        assert_eq!(Mode::from_value(f.value("channel 3 mode")), Mode::Mute);
        f.send(DialogMessage::SetFocus(Some(DialogFocus::Mixer(
            MixerFocus::Mute(2),
        ))));
        f.apply(DialogMessage::FocusPress)?;
        assert_eq!(Mode::from_value(f.value("channel 3 mode")), Mode::Play);
        Ok(())
    }

    #[test]
    fn test_update_tab_does_nothing_on_a_dialog_with_no_controls() -> TestResult {
        let mut f = Fixture::new(NodeKind::Bus(audio_buffers::Layout::Stereo))?;
        assert_eq!(f.send(DialogMessage::FocusNext), []);
        assert_eq!(f.dialog.focus(), None);
        assert_eq!(f.send(DialogMessage::FocusPrevious), []);
        assert_eq!(f.dialog.focus(), None);
        Ok(())
    }
}
