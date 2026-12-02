//! A built-in effect's dialog body: one control per parameter, chosen by its scale and grouped
//! into strips as tall as the tallest, each automatable one beside its curve port button; and the
//! keyboard focus that Tab and presses move through them (`docs/architecture/node-dialogs.md`
//! "Node dialogs").

use iced::widget::{
    Space, Text, button, column, container, pick_list, row, slider, svg, text, tooltip,
};
use iced::{Alignment, Element, Fill, Length, Pixels};
use instruments::{CurveSpec, InstrumentCurve};
use project_model::NodeKind;
use signal_graph::{ParameterInfo, Scale};

use crate::app::Message;
use crate::curve_editor;
use crate::effect_display::DisplayKind;
use crate::focus_target::{focus_target, ringed};
use crate::icon::Icon;
use crate::node_dialog::{DialogFocus, DialogMessage};
use crate::node_parameters::NodeParameters;
use crate::strip_grid::strip_grid;
use crate::theme;
use crate::view::{TOGGLE_PADDING, TOOL_TEXT, toggle_button};

/// The width of one control, and of a strip of them.
const CONTROL_WIDTH: f32 = 104.0;
/// The text size of a choice parameter's pick list.
const PICK_LIST_TEXT: f32 = 12.0;

/// A curve port button's side, in logical pixels.
const PORT_BUTTON: f32 = 20.0;
/// The width a curve port button takes in its focus ring: the button and the ring's padding.
const PORT_ROOM: f32 = PORT_BUTTON + 4.0;

/// A parameter's curve port button: the curve icon while `port` is `None`, else the port's number
/// on a lavender face. A press assigns or takes away the port of parameter `name` and gives the
/// button the keyboard focus `focus`; it is ringed while `focused`.
pub(crate) fn port_button<'a>(
    port: Option<u32>,
    name: String,
    focus: DialogFocus,
    focused: bool,
) -> Element<'a, Message> {
    let face: Element<'a, Message> = match port {
        None => svg(Icon::Curve.handle())
            .width(Length::Fixed(14.0))
            .height(Length::Fixed(14.0))
            .style(theme::tool_icon(false, true))
            .into(),
        Some(number) => text(number.to_string()).size(11).center().into(),
    };
    let face = button(container(face).center(Fill))
        .on_press(Message::Dialog(DialogMessage::TogglePort(name)))
        .padding(0)
        .width(Length::Fixed(PORT_BUTTON))
        .height(Length::Fixed(PORT_BUTTON))
        .style(theme::control_button(port.is_some()));
    let tip = match port {
        None => Icon::Curve.name().to_owned(),
        Some(number) => format!("{} {number}", Icon::Curve.name()),
    };
    let face = tooltip(
        face,
        container(text(tip).size(12))
            .padding([4, 8])
            .style(theme::popup),
        tooltip::Position::FollowCursor,
    );
    ringed(
        focus_target(
            face,
            Message::Dialog(DialogMessage::SetFocus(Some(focus))),
            false,
        ),
        focused,
    )
}

/// The control after `from` (`forward`) or before it in `order`, wrapping at the ends. From no
/// control, or one not in `order`, forward is the first and back the last; `None` if `order` is
/// empty.
pub(crate) fn moved<T: Copy + PartialEq>(from: Option<T>, order: &[T], forward: bool) -> Option<T> {
    let count = order.len();
    if count == 0 {
        return None;
    }
    let next = match (
        from.and_then(|f| order.iter().position(|&i| i == f)),
        forward,
    ) {
        (None, true) => 0,
        (None, false) => count - 1,
        (Some(at), true) => (at + 1) % count,
        (Some(at), false) => (at + count - 1) % count,
    };
    Some(order[next])
}

/// The controls of the effect or instrument of kind `node` whose parameters are `parameters`,
/// with the control or port button at `focus` ringed; empty for a mixer or any other node with
/// no display. The preset picker, if the kind has presets, and the ungrouped parameters come
/// first, in a row; then one strip per group, in rows aligned in columns. An instrument's drawn
/// curves are tiles at the top of their groups' strips, lined up with the controls below them, a group of only curves placed by
/// [`curve_group_place`]. A row with a [row caption](signal_graph::ParameterInfo::row_caption)
/// starts with a strip showing it. The node's display is not part of the panel: the dialog pins
/// it above (`view::node_dialog`).
pub(crate) fn effect_panel<'a>(
    parameters: &NodeParameters<'a>,
    node: &NodeKind,
    focus: Option<DialogFocus>,
) -> Element<'a, Message> {
    let (Some(kind), Some(_)) = (parameters.kind(), DisplayKind::of(node)) else {
        return Space::new().into();
    };
    let infos = parameters.infos();
    // Drawn in Tab order, so the two cannot disagree: the ungrouped first, then each group's run
    // as a strip.
    let order = parameters.shown_order();
    let split = order.partition_point(|&i| infos[i].group.is_empty());
    let (ungrouped, grouped) = order.split_at(split);
    let control = |i: usize| control(parameters, i, focus);
    let ungrouped = row(preset_picker(parameters, kind))
        .extend(ungrouped.iter().map(|&i| control(i)))
        .spacing(16);
    let curves = drawn_curves(node);
    let mut groups: Vec<Group<'_>> = grouped
        .chunk_by(|&a, &b| infos[a].group == infos[b].group)
        .map(|run| {
            let name = run.first().map_or("", |&i| infos[i].group.as_str());
            // A group's row is its first parameter's, shown or not.
            let row = infos.iter().find(|i| i.group == name).map_or(0, |h| h.row);
            Group { name, row, run }
        })
        .collect();
    for (spec, _) in &curves {
        if !groups.iter().any(|g| g.name == spec.group) {
            let at = curve_group_place(&groups, &spec.group, spec.row);
            groups.insert(
                at,
                Group {
                    name: &spec.group,
                    row: spec.row,
                    run: &[],
                },
            );
        }
    }
    let mut rows: Vec<Vec<Element<'a, Message>>> = Vec::new();
    let mut current_row = None;
    for group in &groups {
        if current_row != Some(group.row) {
            current_row = Some(group.row);
            let caption = infos
                .iter()
                .filter(|i| i.row == group.row)
                .find_map(|i| i.row_caption.clone());
            rows.push(caption.map(caption_strip).into_iter().collect());
        }
        let tiles = curves
            .iter()
            .filter(|(spec, _)| spec.group == group.name)
            .map(|(spec, curve)| after_port_room(curve_editor::tile(spec.clone(), curve.clone())));
        let strip = container(
            column![text(capitalised(group.name)).size(13)]
                .extend(tiles)
                .extend(group.run.iter().map(|&i| control(i)))
                .spacing(8),
        )
        .padding(6)
        .style(theme::strip)
        .into();
        if let Some(row) = rows.last_mut() {
            row.push(strip);
        }
    }
    column![ungrouped, strip_grid(rows, 8.0)].spacing(10).into()
}

/// A group strip of a dialog: its name, its row, and its parameters' indices in Tab order (none
/// for a group that only holds curves).
struct Group<'g> {
    name: &'g str,
    row: u32,
    run: &'g [usize],
}

/// The curves instrument `node` draws, each with its spec, in the order its kind declares
/// them: the node's own, or the default; none for any other node.
fn drawn_curves(node: &NodeKind) -> Vec<(CurveSpec, InstrumentCurve)> {
    let NodeKind::Instrument { kind, curves, .. } = node else {
        return Vec::new();
    };
    instruments::curve_specs(kind)
        .unwrap_or_default()
        .into_iter()
        .map(|spec| {
            let curve = spec.pick(curves).clone();
            (spec, curve)
        })
        .collect()
}

/// Where among `groups` a group `name` in `row` that only holds curves goes: after the last
/// group of its row whose name begins its own, and after any group placed there before it that
/// begins the same way (so `filter envelope` follows `filter`, and `operator 1 key scaling`
/// follows `operator 1 envelope`); else at the end of its row.
fn curve_group_place(groups: &[Group<'_>], name: &str, row: u32) -> usize {
    let parent = groups
        .iter()
        .rposition(|g| g.row == row && name.starts_with(g.name));
    match parent {
        Some(at) => {
            let prefix = groups[at].name;
            let siblings = groups[at + 1..]
                .iter()
                .take_while(|g| g.row == row && g.name.starts_with(prefix))
                .count();
            at + 1 + siblings
        }
        None => groups
            .iter()
            .rposition(|g| g.row <= row)
            .map_or(0, |at| at + 1),
    }
}

/// `tile` after a space as wide as a control's curve port button and the gap after it, so it
/// lines up with the controls below it.
fn after_port_room<'a>(tile: Element<'a, Message>) -> Element<'a, Message> {
    row![Space::new().width(Length::Fixed(PORT_ROOM)), tile]
        .spacing(2)
        .into()
}

/// A strip that only shows `caption`, at the start of a row of strips; it takes no focus.
fn caption_strip<'a>(caption: String) -> Element<'a, Message> {
    container(text(caption).size(13))
        .padding(6)
        .style(theme::strip)
        .into()
}

/// A pick list of effect kind `kind`'s presets for the node of `parameters`, showing the preset
/// its values match or, if none, "Custom"; `None` for a kind with no presets.
fn preset_picker<'a>(parameters: &NodeParameters<'_>, kind: &str) -> Option<Element<'a, Message>> {
    let names: Vec<&'static str> = audio_effects::presets(kind).map(|p| p.name).collect();
    if names.is_empty() {
        return None;
    }
    let id = parameters.node();
    let selected = parameters.matching_preset().map(|p| p.name);
    let picker = pick_list(names, selected, move |preset| {
        Message::Dialog(DialogMessage::ApplyPreset { node: id, preset })
    })
    .placeholder("Custom")
    .text_size(12)
    .width(Length::Fill)
    .style(theme::control_pick_list)
    .menu_style(theme::control_menu);
    Some(
        column![text("Preset").size(12), picker]
            .spacing(4)
            .width(Length::Fixed(CONTROL_WIDTH))
            .into(),
    )
}

/// The control for parameter `infos()[index]` of `parameters`, ringed while it has the keyboard
/// focus `focus` and taking the focus when pressed, after its curve port button if it is
/// automatable, or a space as wide if not, so strips stay aligned. A pick list keeps the keyboard
/// and wheel; a slider or toggle leaves them to the focused control.
fn control<'a>(
    parameters: &NodeParameters<'a>,
    index: usize,
    focus: Option<DialogFocus>,
) -> Element<'a, Message> {
    let info = &parameters.infos()[index];
    let keys = matches!(info.scale, Scale::Choice(_));
    let port: Element<'a, Message> = if info.is_automatable() {
        port_button(
            parameters.port(&info.name),
            info.name.clone(),
            DialogFocus::Port(index),
            focus == Some(DialogFocus::Port(index)),
        )
    } else {
        Space::new().width(Length::Fixed(PORT_ROOM)).into()
    };
    let control = ringed(
        focus_target(
            input(parameters, info),
            Message::Dialog(DialogMessage::SetFocus(Some(DialogFocus::Parameter(index)))),
            keys,
        ),
        focus == Some(DialogFocus::Parameter(index)),
    );
    row![port, control]
        .spacing(2)
        .align_y(Alignment::End)
        .into()
}

/// The input for parameter `info` of `parameters`. A toggle is one button named for the
/// parameter, lit while on; any other is labelled with its name, and a slider shows its value as
/// a tooltip. A slider a curve drives is greyed out and follows it; a disabled control
/// ([`NodeParameters::is_enabled`]) is greyed out and takes no edits.
fn input<'a>(parameters: &NodeParameters<'a>, info: &'a ParameterInfo) -> Element<'a, Message> {
    let id = parameters.node();
    let value = parameters.value(&info.name);
    let (min, max) = (info.min, info.max);
    let slide = move |value: f32| {
        Message::Dialog(DialogMessage::Slide {
            node: id,
            name: info.name.clone(),
            value: value.clamp(min, max),
        })
    };
    let set = move |value: f32| {
        Message::Dialog(DialogMessage::SetParameter {
            node: id,
            name: info.name.clone(),
            value,
        })
    };
    let frozen = parameters.is_frozen(info);
    let driven = parameters.is_driven(&info.name);
    let disabled = !parameters.is_enabled(info);
    let styled = |s: iced::widget::Slider<'a, f32, Message>| -> Element<'a, Message> {
        if driven || disabled {
            s.style(theme::slider_driven).into()
        } else {
            s.style(theme::control_slider).into()
        }
    };
    // `iced`'s pick lists and buttons have no disabled state: a disabled one is shown as its
    // value in greyed text. A frozen control shows "Stop to change" (ADR-0088).
    if disabled && !is_slider(&info.scale) {
        let value = text(value_text(info, value))
            .size(11)
            .style(text::secondary);
        return stand_in(info, value);
    }
    if frozen {
        return stand_in(info, text("Stop to change").size(11));
    }
    if info.scale == Scale::Toggle {
        let on = value >= 0.5;
        return container(toggle_button(
            toggle_label(info, on),
            set(if on { 0.0 } else { 1.0 }),
            on,
            !info.group.is_empty(),
        ))
        .width(Length::Fixed(CONTROL_WIDTH))
        .into();
    }
    let input: Element<'a, Message> = match &info.scale {
        Scale::Linear => styled(
            slider(min..=max, value, slide)
                .step(info.step.unwrap_or((max - min) / 1000.0))
                .on_release(Message::Dialog(DialogMessage::Release)),
        ),
        Scale::Logarithmic => styled(
            slider(min.ln()..=max.ln(), value.max(min).ln(), move |v| {
                slide(v.exp())
            })
            .step((max.ln() - min.ln()) / 1000.0)
            .on_release(Message::Dialog(DialogMessage::Release)),
        ),
        Scale::Integer => styled(
            slider(min..=max, value, slide)
                .step(1.0_f32)
                .on_release(Message::Dialog(DialogMessage::Release)),
        ),
        Scale::Choice(options) => {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // a small index
            let selected = options.get(value.round().max(0.0) as usize).cloned();
            pick_list(options.as_slice(), selected, move |choice: String| {
                let index = options.iter().position(|o| *o == choice).unwrap_or(0);
                #[allow(clippy::cast_precision_loss)] // a handful of options
                set(index as f32)
            })
            .text_size(PICK_LIST_TEXT)
            .width(Length::Fill)
            .style(theme::control_pick_list)
            .menu_style(theme::control_menu)
            .into()
        }
        // A toggle is a button, returned above.
        Scale::Toggle => Space::new().into(),
    };
    let input = if is_slider(&info.scale) {
        tooltip(
            input,
            container(text(format_value(info, value)).size(12))
                .padding([4, 8])
                .style(theme::popup),
            tooltip::Position::FollowCursor,
        )
        .into()
    } else {
        input
    };
    column![text(label(info)).size(12), input]
        .spacing(4)
        .width(Length::Fixed(CONTROL_WIDTH))
        .into()
}

/// The text on toggle `info`'s button while it is `on`: its state's label if it names its
/// states, else its [`label`].
fn toggle_label(info: &ParameterInfo, on: bool) -> String {
    match &info.state_labels {
        Some((on_label, _)) if on => on_label.clone(),
        Some((_, off_label)) => off_label.clone(),
        None => label(info),
    }
}

/// Parameter `info`'s value `value` as text: a choice's option, a toggle's state, or the number
/// with its unit ([`format_value`]).
fn value_text(info: &ParameterInfo, value: f32) -> String {
    match &info.scale {
        Scale::Choice(options) => {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // a small index
            let index = value.round().max(0.0) as usize;
            options.get(index).cloned().unwrap_or_default()
        }
        Scale::Toggle => toggle_label(info, value >= 0.5),
        _ => format_value(info, value),
    }
}

/// `body` in place of parameter `info`'s control, taking the control's room so nothing below it
/// moves: under the parameter's name at the control's height, or, for a toggle, whose button
/// carries its name, both within the button's height.
fn stand_in<'a>(info: &ParameterInfo, body: Text<'a>) -> Element<'a, Message> {
    let name = text(label(info)).size(12);
    let height = control_height(&info.scale);
    let content: Element<'a, Message> = if info.scale == Scale::Toggle {
        container(column![name, body].spacing(2))
            .height(height)
            .align_y(Alignment::Center)
            .into()
    } else {
        column![
            name,
            container(body).height(height).align_y(Alignment::Center)
        ]
        .spacing(4)
        .into()
    };
    container(content)
        .width(Length::Fixed(CONTROL_WIDTH))
        .into()
}

/// The height of the control a parameter of `scale` shows: a pick list's for a choice, a
/// toggle button's for a toggle, a slider's otherwise.
fn control_height(scale: &Scale) -> f32 {
    match scale {
        Scale::Toggle => {
            text::LineHeight::default().to_absolute(Pixels(TOOL_TEXT)).0 + 2.0 * TOGGLE_PADDING[0]
        }
        Scale::Choice(_) => {
            text::LineHeight::default()
                .to_absolute(Pixels(PICK_LIST_TEXT))
                .0
                + button::DEFAULT_PADDING.y()
        }
        _ => slider::Slider::<'_, f32, Message>::DEFAULT_HEIGHT,
    }
}

/// Whether a parameter of `scale` is shown as a slider.
pub(crate) fn is_slider(scale: &Scale) -> bool {
    matches!(scale, Scale::Linear | Scale::Logarithmic | Scale::Integer)
}

/// `text` with its first letter in capitals.
pub(crate) fn capitalised(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// A parameter's label: its name without its group's prefix, capitalised, so `"band 1 q"` in
/// group `"band 1"` is `"Q"`; a name that is all prefix, such as `"ceiling"` in group
/// `"ceiling"`, is kept whole.
/// A parameter's own [`label`](ParameterInfo::label), if it declares one, takes its place.
fn label(info: &ParameterInfo) -> String {
    if let Some(label) = &info.label {
        return label.clone();
    }
    let name = info
        .name
        .strip_prefix(info.group.as_str())
        .map(str::trim_start)
        .filter(|rest| !rest.is_empty())
        .unwrap_or(info.name.as_str());
    capitalised(name)
}

/// `value` with its unit, to the decimal places of the parameter's declared step if it has one,
/// else to a precision that suits its size; hertz from 1000 up as kilohertz; the parameter's
/// maximum label, if it has one, at the maximum; multiplied by its display factor, if it has one.
pub(crate) fn format_value(info: &ParameterInfo, value: f32) -> String {
    if let Some(label) = info.max_label.as_ref().filter(|_| value >= info.max) {
        return label.clone();
    }
    let value = value * info.display_factor.unwrap_or(1.0);
    let (value, unit) = match info.unit.as_str() {
        "Hz" if value >= 1000.0 => (value / 1000.0, "kHz"),
        unit => (value, unit),
    };
    let number = if let Some(places) = info.step.and_then(step_places) {
        format!("{value:.places$}")
    } else if info.scale == Scale::Integer || value.abs() >= 100.0 {
        format!("{value:.0}")
    } else if value.abs() >= 10.0 {
        format!("{value:.1}")
    } else {
        format!("{value:.2}")
    };
    if unit.is_empty() {
        number
    } else {
        format!("{number} {unit}")
    }
}

/// The decimal places a step of `step` needs: the fewest, up to 6, that write it exactly, such
/// as 0 for 1, 1 for 0.5 and 2 for 0.01 or 0.25; `None` unless it is positive and finite.
fn step_places(step: f32) -> Option<usize> {
    if !(step.is_finite() && step > 0.0) {
        return None;
    }
    let mut scaled = f64::from(step);
    for places in 0..6 {
        if (scaled - scaled.round()).abs() < 1e-4 * scaled.max(1.0) {
            return Some(places);
        }
        scaled *= 10.0;
    }
    Some(6)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_filter_orders_show_as_the_same_rolloff() -> Result<(), String> {
        let eq = audio_effects::parameter_infos("parametric-eq").ok_or("no equalizer")?;
        let synth = instruments::parameter_infos("synth").ok_or("no synth")?;
        let orders: Vec<&ParameterInfo> = eq
            .iter()
            .chain(&synth)
            .filter(|i| i.name.ends_with(" order"))
            .collect();
        assert_eq!(orders.len(), 3, "high-pass, low-pass and synth");
        for info in orders {
            assert_eq!(label(info), "Rolloff", "{}", info.name);
            assert!(is_slider(&info.scale), "{}", info.name);
            assert_eq!(format_value(info, 2.0), "12 dB/octave", "{}", info.name);
        }
        Ok(())
    }

    #[test]
    fn test_control_height_holds_a_toggles_stand_in() {
        let line = |size: f32| text::LineHeight::default().to_absolute(Pixels(size)).0;
        // A toggle's stand-in: its name (12) over the body (11), 2 apart.
        assert!(line(12.0) + 2.0 + line(11.0) <= control_height(&Scale::Toggle));
        // Elsewhere the body (11) sits in the control's own height.
        assert!(line(11.0) <= control_height(&Scale::Linear));
        assert!(control_height(&Scale::Choice(Vec::new())) > control_height(&Scale::Linear));
    }

    #[test]
    fn test_label_strips_the_group_and_capitalises() {
        let info = ParameterInfo::new("band 3 q", 0.1, 18.0, 0.7).with_group("band 3");
        assert_eq!(label(&info), "Q");
        assert_eq!(
            label(&ParameterInfo::new("cutoff", 20.0, 2e4, 80.0)),
            "Cutoff"
        );
        assert_eq!(capitalised(""), "");
        let whole = ParameterInfo::new("ceiling", -24.0, 0.0, -1.0).with_group("ceiling");
        assert_eq!(label(&whole), "Ceiling");
    }

    #[test]
    fn test_format_value_scales_units_and_precision() {
        let hz = ParameterInfo::new("cutoff", 20.0, 2e4, 80.0).with_unit("Hz");
        assert_eq!(format_value(&hz, 80.0), "80.0 Hz");
        assert_eq!(format_value(&hz, 250.0), "250 Hz");
        assert_eq!(format_value(&hz, 12_000.0), "12.0 kHz");
        assert_eq!(format_value(&hz, 1_500.0), "1.50 kHz");
        let db = ParameterInfo::new("gain", -24.0, 24.0, 0.0).with_unit("dB");
        assert_eq!(format_value(&db, -3.25), "-3.25 dB");
        let order = ParameterInfo::new("order", 1.0, 8.0, 2.0).with_scale(Scale::Integer);
        assert_eq!(format_value(&order, 4.0), "4");
        let ratio = ParameterInfo::new("ratio", 1.0, 100.0, 4.0).with_max_label("∞");
        assert_eq!(format_value(&ratio, 4.0), "4.00");
        assert_eq!(format_value(&ratio, 100.0), "∞");
    }

    #[test]
    fn test_format_value_takes_precision_from_a_declared_step() {
        let gain = ParameterInfo::new("gain", -96.0, 12.0, 0.0)
            .with_unit("dB")
            .with_step(1.0);
        assert_eq!(format_value(&gain, -3.0), "-3 dB");
        assert_eq!(format_value(&gain, -2.6), "-3 dB");
        let pan = ParameterInfo::new("pan", -1.0, 1.0, 0.0).with_step(0.01);
        assert_eq!(format_value(&pan, 0.35), "0.35");
        let coarse = ParameterInfo::new("time", 0.0, 500.0, 0.0).with_step(0.5);
        assert_eq!(format_value(&coarse, 12.5), "12.5");
        assert_eq!(step_places(0.0), None);
        assert_eq!(step_places(10.0), Some(0));
        assert_eq!(step_places(0.25), Some(2));
        assert_eq!(step_places(0.01), Some(2));
    }

    #[test]
    fn test_toggle_label_names_each_state_or_falls_back_to_the_name() {
        let plain = ParameterInfo::new("band 1 enabled", 0.0, 1.0, 0.0)
            .with_scale(Scale::Toggle)
            .with_group("band 1");
        assert_eq!(toggle_label(&plain, true), "Enabled");
        assert_eq!(toggle_label(&plain, false), "Enabled");
        let named = plain.with_state_labels("Enabled", "Disabled");
        assert_eq!(toggle_label(&named, true), "Enabled");
        assert_eq!(toggle_label(&named, false), "Disabled");
    }

    #[test]
    fn test_moved_wraps_and_starts_from_the_ends() {
        let order = [1, 4, 0];
        assert_eq!(moved(None, &order, true), Some(1));
        assert_eq!(moved(None, &order, false), Some(0));
        assert_eq!(moved(Some(4), &order, true), Some(0));
        assert_eq!(moved(Some(0), &order, true), Some(1));
        assert_eq!(moved(Some(1), &order, false), Some(0));
        assert_eq!(moved(Some(9), &order, true), Some(1));
        assert_eq!(moved(Some(0), &[], true), None);
    }

    #[test]
    fn test_is_slider_covers_the_numeric_scales() {
        assert!(is_slider(&Scale::Linear) && is_slider(&Scale::Logarithmic));
        assert!(is_slider(&Scale::Integer));
        assert!(!is_slider(&Scale::Toggle) && !is_slider(&Scale::Choice(Vec::new())));
    }
}
