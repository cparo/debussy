//! Edits: reversible commands on the project state (`docs/architecture/project.md` "Undo
//! history").
//!
//! Applying an edit either changes the state and returns the edit that reverses it exactly, or
//! refuses with an error and leaves the state unchanged.

use std::collections::{BTreeMap, BTreeSet};

use audio_buffers::Layout;

use crate::error::Error;
use crate::notation::Notation;
use crate::routing::{
    self, Connection, ConnectionId, Endpoint, InstrumentCurve, Node, NodeId, NodeKind,
};
use crate::state::{Clip, CurveLane, State, Track};
use crate::tempo::Tempo;
use crate::types::{ClipId, CurveId, TrackId, TrackKind};
use crate::zones::{SampleZone, check_zones};

/// One reversible change to the project state. A gesture made of several changes is a
/// [`Edit::Batch`], undone as one.
#[derive(Debug, Clone, PartialEq)]
pub enum Edit {
    /// Inserts a whole track, with its clips, at `index` in the track order.
    InsertTrack {
        /// Where it goes; at most the number of tracks.
        index: usize,
        /// The track.
        track: Track,
    },
    /// Removes a track and its clips.
    RemoveTrack(TrackId),
    /// Renames a track.
    RenameTrack {
        /// The track.
        track: TrackId,
        /// Its new name.
        name: String,
    },
    /// Sets a MIDI track's key and pitch names.
    SetNotation {
        /// The track; a MIDI track.
        track: TrackId,
        /// Its new key and names.
        notation: Notation,
    },
    /// Moves a track to `index` in the track order.
    MoveTrack {
        /// The track.
        track: TrackId,
        /// Where it ends up; less than the number of tracks.
        index: usize,
    },
    /// Inserts a clip on a track at `layer`, 0 being the bottom.
    InsertClip {
        /// The track.
        track: TrackId,
        /// The layer; at most the number of clips on the track.
        layer: usize,
        /// The clip's id, unused anywhere in the state.
        id: ClipId,
        /// The clip.
        clip: Clip,
    },
    /// Removes a clip.
    RemoveClip(ClipId),
    /// Changes a clip in place, keeping its track and layer.
    ReplaceClip {
        /// The clip.
        id: ClipId,
        /// Its new properties.
        clip: Clip,
    },
    /// Inserts a routing node at `index` in the node list.
    InsertNode {
        /// Where it goes; at most the number of nodes.
        index: usize,
        /// The node.
        node: Node,
    },
    /// Removes a routing node, which must have no connections.
    RemoveNode(NodeId),
    /// Sets an effect or mixer parameter, or with `None` returns it to its default.
    SetParameter {
        /// The effect or mixer node.
        node: NodeId,
        /// The parameter's name.
        name: String,
        /// The value.
        value: Option<f32>,
    },
    /// Replaces a sampler's zones (`docs/architecture/instruments.md` "Sampler").
    SetZones {
        /// The sampler node.
        node: NodeId,
        /// Its new zones, first match first.
        zones: Vec<SampleZone>,
    },
    /// Draws one of an instrument's curves, or with `None` returns it to its default
    /// (`docs/architecture/instruments.md` "Curve envelopes").
    SetInstrumentCurve {
        /// The instrument node.
        node: NodeId,
        /// The curve's name, as the instrument kind declares it.
        name: String,
        /// The curve.
        curve: Option<InstrumentCurve>,
    },
    /// Sets a mixer's number of channels. Channels are added at the end; fewer channels, as when
    /// undoing an addition, are refused while a removed channel is connected. Parameter values
    /// are kept as they are.
    SetMixerChannels {
        /// The mixer node.
        node: NodeId,
        /// The number of channels, at least 1.
        channels: usize,
    },
    /// Sets a feedback delay's time.
    SetDelay {
        /// The feedback-delay node.
        node: NodeId,
        /// The time, in seconds.
        seconds: f64,
    },
    /// Points a MIDI output node at another endpoint.
    SetMidiPort {
        /// The MIDI output node.
        node: NodeId,
        /// The endpoint's platform identifier.
        port: String,
        /// The endpoint's name, for display.
        name: String,
    },
    /// Adds a connection at `index` in the connection list.
    Connect {
        /// Where it goes; at most the number of connections.
        index: usize,
        /// The connection.
        connection: Connection,
    },
    /// Removes a connection.
    Disconnect(ConnectionId),
    /// Sets where a mono signal entering a stereo input through a connection is panned.
    SetPan {
        /// The connection.
        connection: ConnectionId,
        /// The pan, −1 to 1.
        pan: f32,
    },
    /// Sets how a connection's wires run on the patch board.
    ShapeWire {
        /// The connection.
        connection: ConnectionId,
        /// Its new shape.
        shape: crate::routing::WireShape,
    },
    /// Moves a node on the patch board; `None` returns it to the automatic layout.
    MoveNode {
        /// The node.
        node: NodeId,
        /// Its new position.
        position: Option<crate::routing::Position>,
    },
    /// Moves the project output's L and R up or down the patch board; `None` returns them to
    /// the automatic layout.
    MoveOutput(Option<f32>),
    /// Sets the project's tempo and meter.
    SetTempo(Tempo),
    /// Inserts an automation curve lane at `index` in the curve order.
    InsertCurve {
        /// Where it goes; at most the number of curves.
        index: usize,
        /// The lane.
        lane: CurveLane,
    },
    /// Removes an automation curve lane, which must have no connections.
    RemoveCurve(CurveId),
    /// Renames an automation curve lane.
    RenameCurve {
        /// The curve.
        curve: CurveId,
        /// Its new name.
        name: String,
    },
    /// Replaces a curve's points. A [`modulation::Curve`] is always valid, so points that are
    /// not a function of time are refused when the curve is made.
    SetCurve {
        /// The curve lane.
        id: CurveId,
        /// Its new curve.
        curve: modulation::Curve,
    },
    /// Gives a parameter curve port `port`. Refused for a parameter that cannot be automated
    /// (see [`signal_graph::ParameterInfo::is_automatable`]), already has a port, or for a port
    /// number another parameter of the node takes.
    AssignCurvePort {
        /// The effect or mixer node.
        node: NodeId,
        /// The parameter's name.
        parameter: String,
        /// The port number, from 1.
        port: u32,
    },
    /// Takes a parameter's curve port away; the port must have no connection.
    UnassignCurvePort {
        /// The node.
        node: NodeId,
        /// The parameter's name.
        parameter: String,
    },
    /// Replaces the whole state, as when restoring a named version.
    Restore(State),
    /// Several edits applied in order, as one.
    Batch(Vec<Edit>),
}

impl Edit {
    /// Applies the edit to `state`, returning the edit that reverses it.
    ///
    /// # Errors
    ///
    /// Any [`Error`] for an edit that does not fit the state, which is then unchanged.
    pub fn apply(self, state: &mut State) -> Result<Edit, Error> {
        match self {
            Edit::InsertTrack { index, track } => {
                check_index(index, state.tracks.len() + 1)?;
                if state.track(track.id).is_some() {
                    return Err(Error::TrackExists(track.id));
                }
                check_track(&track, &clip_ids(state))?;
                let id = track.id;
                state.tracks.insert(index, track);
                Ok(Edit::RemoveTrack(id))
            }
            Edit::RemoveTrack(id) => {
                let index = state.track_index(id)?;
                check_unconnected(state, Endpoint::Track(id))?;
                let track = state.tracks.remove(index);
                Ok(Edit::InsertTrack { index, track })
            }
            Edit::RenameTrack { track, name } => {
                let old = std::mem::replace(&mut state.track_mut(track)?.name, name);
                Ok(Edit::RenameTrack { track, name: old })
            }
            Edit::SetNotation { track, notation } => {
                notation.check()?;
                let target = state.track_mut(track)?;
                let Some(current) = target.notation.as_mut() else {
                    return Err(Error::KindMismatch);
                };
                let old = std::mem::replace(current, notation);
                Ok(Edit::SetNotation {
                    track,
                    notation: old,
                })
            }
            Edit::MoveTrack { track, index } => {
                let from = state.track_index(track)?;
                check_index(index, state.tracks.len())?;
                let moved = state.tracks.remove(from);
                state.tracks.insert(index, moved);
                Ok(Edit::MoveTrack { track, index: from })
            }
            Edit::InsertClip {
                track,
                layer,
                id,
                clip,
            } => {
                if state.clip(id).is_some() {
                    return Err(Error::ClipExists(id));
                }
                let target = state.track_mut(track)?;
                check_index(layer, target.clips.len() + 1)?;
                clip.check(target.kind)?;
                target.clips.insert(layer, (id, clip));
                Ok(Edit::RemoveClip(id))
            }
            Edit::RemoveClip(id) => {
                let (track, layer) = state.find_clip(id).ok_or(Error::UnknownClip(id))?;
                let (_, clip) = state.track_mut(track)?.clips.remove(layer);
                Ok(Edit::InsertClip {
                    track,
                    layer,
                    id,
                    clip,
                })
            }
            Edit::ReplaceClip { id, clip } => {
                let (track, layer) = state.find_clip(id).ok_or(Error::UnknownClip(id))?;
                let target = state.track_mut(track)?;
                clip.check(target.kind)?;
                let old = std::mem::replace(&mut target.clips[layer].1, clip);
                Ok(Edit::ReplaceClip { id, clip: old })
            }
            Edit::InsertNode { index, node } => {
                check_index(index, state.nodes.len() + 1)?;
                if state.node(node.id).is_some() {
                    return Err(Error::NodeExists(node.id));
                }
                routing::check_node(&node)?;
                let id = node.id;
                state.nodes.insert(index, node);
                Ok(Edit::RemoveNode(id))
            }
            Edit::RemoveNode(id) => {
                let index = node_index(state, id)?;
                check_unconnected(state, Endpoint::Node(id))?;
                let node = state.nodes.remove(index);
                Ok(Edit::InsertNode { index, node })
            }
            Edit::SetParameter { node, name, value } => {
                if value.is_some_and(|v| !v.is_finite()) {
                    return Err(Error::InvalidValue);
                }
                let index = node_index(state, node)?;
                let (NodeKind::Effect { parameters, .. }
                | NodeKind::Instrument { parameters, .. }
                | NodeKind::Mixer { parameters, .. }) = &mut state.nodes[index].kind
                else {
                    return Err(Error::WrongNodeKind(node));
                };
                let old = match value {
                    Some(value) => parameters.insert(name.clone(), value),
                    None => parameters.remove(&name),
                };
                Ok(Edit::SetParameter {
                    node,
                    name,
                    value: old,
                })
            }
            Edit::SetZones { node, zones } => {
                let index = node_index(state, node)?;
                let NodeKind::Instrument {
                    kind,
                    zones: current,
                    ..
                } = &mut state.nodes[index].kind
                else {
                    return Err(Error::WrongNodeKind(node));
                };
                check_zones(kind, &zones)?;
                let old = std::mem::replace(current, zones);
                Ok(Edit::SetZones { node, zones: old })
            }
            Edit::SetInstrumentCurve { node, name, curve } => {
                let index = node_index(state, node)?;
                let NodeKind::Instrument { kind, curves, .. } = &mut state.nodes[index].kind else {
                    return Err(Error::WrongNodeKind(node));
                };
                if let Some(curve) = &curve {
                    let one = BTreeMap::from([(name.clone(), curve.clone())]);
                    routing::check_curves(kind, &one)?;
                }
                let old = match curve {
                    Some(curve) => curves.insert(name.clone(), curve),
                    None => curves.remove(&name),
                };
                Ok(Edit::SetInstrumentCurve {
                    node,
                    name,
                    curve: old,
                })
            }
            Edit::SetMixerChannels { node, channels } => {
                routing::check_channels(channels)?;
                let endpoint = Endpoint::Node(node);
                let removed = |c: &Connection| c.to == endpoint && c.input >= channels;
                if state.connections.iter().any(removed) {
                    return Err(Error::StillConnected(endpoint));
                }
                let index = node_index(state, node)?;
                let kept = audio_effects::mixer_parameter_infos(channels);
                let assigned = &state.nodes[index].curve_ports;
                if let Some(name) = assigned
                    .keys()
                    .find(|n| !kept.iter().any(|i| &i.name == *n))
                {
                    return Err(Error::StillAssigned(node, name.clone()));
                }
                let NodeKind::Mixer {
                    channels: current, ..
                } = &mut state.nodes[index].kind
                else {
                    return Err(Error::WrongNodeKind(node));
                };
                let old = std::mem::replace(current, channels);
                Ok(Edit::SetMixerChannels {
                    node,
                    channels: old,
                })
            }
            Edit::SetDelay { node, seconds } => {
                routing::check_delay(seconds)?;
                let index = node_index(state, node)?;
                let NodeKind::FeedbackDelay {
                    seconds: current, ..
                } = &mut state.nodes[index].kind
                else {
                    return Err(Error::WrongNodeKind(node));
                };
                let old = std::mem::replace(current, seconds);
                Ok(Edit::SetDelay { node, seconds: old })
            }
            Edit::SetMidiPort { node, port, name } => {
                routing::check_port(&port, &name)?;
                let index = node_index(state, node)?;
                let NodeKind::MidiOut {
                    port: current_port,
                    name: current_name,
                } = &mut state.nodes[index].kind
                else {
                    return Err(Error::WrongNodeKind(node));
                };
                Ok(Edit::SetMidiPort {
                    node,
                    port: std::mem::replace(current_port, port),
                    name: std::mem::replace(current_name, name),
                })
            }
            Edit::Connect { index, connection } => {
                check_index(index, state.connections.len() + 1)?;
                check_connection(state, &connection)?;
                let id = connection.id;
                state.connections.insert(index, connection);
                Ok(Edit::Disconnect(id))
            }
            Edit::Disconnect(id) => {
                let index = connection_index(state, id)?;
                let connection = state.connections.remove(index);
                Ok(Edit::Connect { index, connection })
            }
            Edit::SetPan { connection, pan } => {
                routing::check_pan(pan)?;
                let index = connection_index(state, connection)?;
                let old = std::mem::replace(&mut state.connections[index].pan, pan);
                Ok(Edit::SetPan {
                    connection,
                    pan: old,
                })
            }
            Edit::ShapeWire { connection, shape } => {
                shape.check()?;
                let index = connection_index(state, connection)?;
                let old = std::mem::replace(&mut state.connections[index].shape, shape);
                Ok(Edit::ShapeWire {
                    connection,
                    shape: old,
                })
            }
            Edit::MoveNode { node, position } => {
                if let Some(p) = position {
                    routing::check_coordinate(p.x)?;
                    routing::check_coordinate(p.y)?;
                }
                let index = node_index(state, node)?;
                let old = std::mem::replace(&mut state.nodes[index].position, position);
                Ok(Edit::MoveNode {
                    node,
                    position: old,
                })
            }
            Edit::MoveOutput(y) => {
                if let Some(y) = y {
                    routing::check_coordinate(y)?;
                }
                Ok(Edit::MoveOutput(std::mem::replace(&mut state.output_y, y)))
            }
            Edit::SetTempo(tempo) => {
                tempo.check()?;
                Ok(Edit::SetTempo(std::mem::replace(&mut state.tempo, tempo)))
            }
            Edit::InsertCurve { index, lane } => {
                check_index(index, state.curves.len() + 1)?;
                if state.curve(lane.id).is_some() {
                    return Err(Error::CurveExists(lane.id));
                }
                let id = lane.id;
                state.curves.insert(index, lane);
                Ok(Edit::RemoveCurve(id))
            }
            Edit::RemoveCurve(id) => {
                let index = state.curve_index(id)?;
                check_unconnected(state, Endpoint::Curve(id))?;
                let lane = state.curves.remove(index);
                Ok(Edit::InsertCurve { index, lane })
            }
            Edit::RenameCurve { curve, name } => {
                let index = state.curve_index(curve)?;
                let old = std::mem::replace(&mut state.curves[index].name, name);
                Ok(Edit::RenameCurve { curve, name: old })
            }
            Edit::SetCurve { id, curve } => {
                let index = state.curve_index(id)?;
                let old = std::mem::replace(&mut state.curves[index].curve, curve);
                Ok(Edit::SetCurve { id, curve: old })
            }
            Edit::AssignCurvePort {
                node,
                parameter,
                port,
            } => {
                let index = node_index(state, node)?;
                let target = &state.nodes[index];
                if target.curve_ports.contains_key(&parameter) {
                    return Err(Error::AlreadyAssigned(node, parameter));
                }
                if port == 0 || target.curve_port_parameter(port).is_some() {
                    return Err(Error::CurvePortTaken(node, port));
                }
                match routing::parameter_info(&target.kind, &parameter) {
                    routing::Lookup::Known { automatable: true } => {}
                    _ => return Err(Error::NotAutomatable(node, parameter)),
                }
                state.nodes[index]
                    .curve_ports
                    .insert(parameter.clone(), port);
                Ok(Edit::UnassignCurvePort { node, parameter })
            }
            Edit::UnassignCurvePort { node, parameter } => {
                let index = node_index(state, node)?;
                let Some(&port) = state.nodes[index].curve_ports.get(&parameter) else {
                    return Err(Error::NotAssigned(node, parameter));
                };
                check_unconnected(state, Endpoint::CurvePort(node, port))?;
                state.nodes[index].curve_ports.remove(&parameter);
                Ok(Edit::AssignCurvePort {
                    node,
                    parameter,
                    port,
                })
            }
            Edit::Restore(new) => {
                check_state(&new)?;
                Ok(Edit::Restore(std::mem::replace(state, new)))
            }
            Edit::Batch(edits) => {
                let mut inverses = Vec::with_capacity(edits.len());
                for edit in edits {
                    match edit.apply(state) {
                        Ok(inverse) => inverses.push(inverse),
                        Err(error) => {
                            roll_back(state, inverses);
                            return Err(error);
                        }
                    }
                }
                inverses.reverse();
                Ok(Edit::Batch(inverses))
            }
        }
    }
}

/// Undoes already-applied edits of a refused batch, latest first.
fn roll_back(state: &mut State, inverses: Vec<Edit>) {
    for inverse in inverses.into_iter().rev() {
        // An inverse always fits the state its edit produced.
        let _ = inverse.apply(state);
    }
}

/// Checks `index` is below `limit`.
fn check_index(index: usize, limit: usize) -> Result<(), Error> {
    if index < limit {
        Ok(())
    } else {
        Err(Error::IndexOutOfRange { index, limit })
    }
}

/// Every clip id in the state.
fn clip_ids(state: &State) -> BTreeSet<ClipId> {
    state
        .tracks
        .iter()
        .flat_map(|track| track.clips.iter().map(|(id, _)| *id))
        .collect()
}

/// Checks a track's clips are valid and their ids are not in `taken` or repeated.
fn check_track(track: &Track, taken: &BTreeSet<ClipId>) -> Result<(), Error> {
    let mut seen = BTreeSet::new();
    for (id, clip) in &track.clips {
        if taken.contains(id) || !seen.insert(*id) {
            return Err(Error::ClipExists(*id));
        }
        clip.check(track.kind)?;
    }
    match &track.notation {
        Some(notation) if track.kind == TrackKind::Midi => notation.check(),
        None if track.kind != TrackKind::Midi => Ok(()),
        _ => Err(Error::KindMismatch),
    }
}

fn node_index(state: &State, id: NodeId) -> Result<usize, Error> {
    state
        .nodes
        .iter()
        .position(|node| node.id == id)
        .ok_or(Error::UnknownNode(id))
}

fn connection_index(state: &State, id: ConnectionId) -> Result<usize, Error> {
    state
        .connections
        .iter()
        .position(|c| c.id == id)
        .ok_or(Error::UnknownConnection(id))
}

fn check_unconnected(state: &State, endpoint: Endpoint) -> Result<(), Error> {
    match state.connections_of(endpoint).next() {
        Some(_) => Err(Error::StillConnected(endpoint)),
        None => Ok(()),
    }
}

/// Whether `endpoint` can have an output (`output` true) or input port `port`. Effects' ports are
/// not known to the model and are checked by `signal_graph`; a mixer has an input per channel and
/// one output; an instrument has one input and one output, each port 0; a MIDI output has one
/// input, port 0. A curve has one output and a curve port one input, each port 0. A track, audio or
/// MIDI, has one output, port 0.
fn has_port(state: &State, endpoint: Endpoint, output: bool, port: usize) -> bool {
    match endpoint {
        Endpoint::Curve(_) => output && port == 0,
        Endpoint::CurvePort(..) => !output && port == 0,
        Endpoint::Track(_) => output && port == 0,
        Endpoint::Output => !output && port == 0,
        Endpoint::Node(id) => match state.node(id).map(|node| &node.kind) {
            Some(NodeKind::Effect { .. }) => true,
            Some(NodeKind::Mixer { channels, .. }) => match output {
                true => port == 0,
                false => port < *channels,
            },
            Some(
                NodeKind::Instrument { .. } | NodeKind::Bus(_) | NodeKind::FeedbackDelay { .. },
            ) => port == 0,
            Some(NodeKind::MidiOut { .. }) => !output && port == 0,
            None => false,
        },
    }
}

/// The layout of an audio or control port, where the model knows it; effects' ports are
/// `signal_graph`'s. A MIDI track's event output and an instrument's event input have none.
fn port_layout(state: &State, endpoint: Endpoint, output: bool) -> Option<Layout> {
    match endpoint {
        Endpoint::Track(id) => state.track(id).and_then(|t| t.layout()),
        Endpoint::Output => Some(Layout::Stereo),
        Endpoint::Node(id) => match state.node(id).map(|node| &node.kind) {
            Some(NodeKind::Mixer { .. }) => {
                Some(if output { Layout::Stereo } else { Layout::Mono })
            }
            Some(NodeKind::Bus(layout) | NodeKind::FeedbackDelay { layout, .. }) => Some(*layout),
            Some(NodeKind::Instrument { .. }) => output.then_some(Layout::Stereo),
            Some(NodeKind::Effect { .. } | NodeKind::MidiOut { .. }) | None => None,
        },
        Endpoint::Curve(_) | Endpoint::CurvePort(..) => Some(Layout::Mono),
    }
}

/// Whether a port carries events: a MIDI track's output, or an instrument's or MIDI output's
/// input 0.
fn is_event(state: &State, endpoint: Endpoint, output: bool, port: usize) -> bool {
    match endpoint {
        Endpoint::Track(id) => output && state.track(id).is_some_and(|t| t.kind == TrackKind::Midi),
        Endpoint::Node(id) => {
            !output
                && port == 0
                && matches!(
                    state.node(id).map(|node| &node.kind),
                    Some(NodeKind::Instrument { .. } | NodeKind::MidiOut { .. })
                )
        }
        _ => false,
    }
}

/// Checks a new connection against the state: a fresh id, existing endpoints with such ports,
/// sides only of ports that may be stereo, and no duplicate.
fn check_connection(state: &State, connection: &Connection) -> Result<(), Error> {
    if state.connection(connection.id).is_some() {
        return Err(Error::ConnectionExists(connection.id));
    }
    routing::check_pan(connection.pan)?;
    connection.shape.check()?;
    let ends = [
        (connection.from, true, connection.output),
        (connection.to, false, connection.input),
    ];
    if connection.from.is_control() != connection.to.is_control()
        || is_event(state, connection.from, true, connection.output)
            != is_event(state, connection.to, false, connection.input)
    {
        return Err(Error::WrongPortType);
    }
    for (endpoint, output, port) in ends {
        match endpoint {
            Endpoint::Track(id) if state.track(id).is_none() => {
                return Err(Error::UnknownTrack(id));
            }
            Endpoint::Node(id) if state.node(id).is_none() => return Err(Error::UnknownNode(id)),
            Endpoint::Curve(id) if state.curve(id).is_none() => {
                return Err(Error::UnknownCurve(id));
            }
            Endpoint::CurvePort(id, _) if state.node(id).is_none() => {
                return Err(Error::UnknownNode(id));
            }
            Endpoint::CurvePort(..) if !output && !state.has_endpoint(endpoint) => {
                return Err(Error::NoSuchPort(endpoint));
            }
            _ if !has_port(state, endpoint, output, port) => {
                return Err(Error::NoSuchPort(endpoint));
            }
            _ => {}
        }
    }
    let sides = [
        (
            connection.from,
            true,
            connection.output,
            connection.from_side,
        ),
        (connection.to, false, connection.input, connection.to_side),
    ];
    for (endpoint, output, port, side) in sides {
        let one_channel = port_layout(state, endpoint, output) == Some(Layout::Mono)
            || is_event(state, endpoint, output, port);
        if side.is_some() && one_channel {
            return Err(Error::SideOfMonoPort(endpoint));
        }
    }
    let same = |c: &Connection| {
        (c.from, c.output, c.from_side, c.to, c.input, c.to_side)
            == (
                connection.from,
                connection.output,
                connection.from_side,
                connection.to,
                connection.input,
                connection.to_side,
            )
    };
    if state.connections.iter().any(same) {
        return Err(Error::AlreadyConnected);
    }
    if matches!(connection.to, Endpoint::CurvePort(..))
        && state.connections.iter().any(|c| c.to == connection.to)
    {
        return Err(Error::PortTaken(connection.to));
    }
    Ok(())
}

/// Checks a whole state: unique ids, valid clips and nodes, connections that fit.
fn check_state(state: &State) -> Result<(), Error> {
    let mut tracks = BTreeSet::new();
    let mut clips = BTreeSet::new();
    for track in &state.tracks {
        if !tracks.insert(track.id) {
            return Err(Error::TrackExists(track.id));
        }
        check_track(track, &clips)?;
        clips.extend(track.clips.iter().map(|(id, _)| *id));
    }
    let mut nodes = BTreeSet::new();
    for node in &state.nodes {
        if !nodes.insert(node.id) {
            return Err(Error::NodeExists(node.id));
        }
        routing::check_node(node)?;
    }
    let mut curves = BTreeSet::new();
    for lane in &state.curves {
        if !curves.insert(lane.id) {
            return Err(Error::CurveExists(lane.id));
        }
    }
    let mut built = State {
        tracks: state.tracks.clone(),
        nodes: state.nodes.clone(),
        connections: Vec::with_capacity(state.connections.len()),
        output_y: state.output_y,
        tempo: state.tempo,
        curves: state.curves.clone(),
    };
    state.tempo.check()?;
    if let Some(y) = state.output_y {
        routing::check_coordinate(y)?;
    }
    for connection in &state.connections {
        check_connection(&built, connection)?;
        built.connections.push(connection.clone());
    }
    Ok(())
}
