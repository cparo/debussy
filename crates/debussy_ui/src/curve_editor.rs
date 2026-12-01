//! An instrument curve drawn on a canvas, small as a group strip's tile or large as the dialog's
//! curve editor (`docs/architecture/node-dialogs.md` "Curve editor", ADR-0182). An envelope runs
//! over a log time axis, its sustain anchor followed by a fixed-width hatched gap where the note
//! holds; a keyboard curve runs over the notes, 0 to 127. The editor adds axes and labels, and
//! the presses and drags that edit the curve.

use iced::widget::canvas::{self, Event, Frame, Geometry, Path, Program, Stroke, Text};
use iced::widget::{Space, button, canvas as canvas_widget, column, container, row, text, tooltip};
use iced::{
    Alignment, Color, Element, Fill, Length, Point, Rectangle, Renderer, Size, Theme, Vector,
    keyboard, mouse,
};
use instruments::{CurveRole, CurveSpec, InstrumentCurve};
use modulation::{Anchor, MAX_ENVELOPE_SECONDS, MAX_NOTE};
use project_model::notation::pitch_name;
use project_model::{Key, State};

use crate::app::Message;
use crate::curve_editing::{CurveEditing, CurvePress};
use crate::curve_lane::Grab;
use crate::effect_panel::capitalised;
use crate::node_dialog::DialogMessage;
use crate::plot::{BOTTOM_GUTTER, LABEL_SIZE, LEFT_GUTTER};
use crate::theme::{self, CONTROL, tokens, tone_of};

/// A tile's size, in logical pixels.
pub(crate) const TILE_SIZE: Size = Size::new(104.0, 44.0);
/// The editor's height, in logical pixels.
pub(crate) const EDITOR_HEIGHT: f32 = 300.0;
/// The time at which an envelope's log axis turns from nearly linear to logarithmic, in
/// seconds: the axis spaces `ln(1 + t / KNEE)` evenly.
const KNEE: f64 = 0.01;
/// The least time an envelope's axis shows, in seconds.
const MIN_EXTENT: f64 = 0.5;
/// How far past its last anchor an envelope's axis runs, as a multiple of the anchor's time.
const EXTENT_ROOM: f64 = 1.5;
/// The hatched gap at a sustain anchor in a tile, in logical pixels.
const TILE_GAP: f32 = 8.0;
/// The hatched gap at a sustain anchor in the editor, in logical pixels.
const EDITOR_GAP: f32 = 28.0;
/// The spacing of the gap's hatching, in logical pixels.
const HATCH_STEP: f32 = 5.0;
/// Samples drawn along each Bézier segment.
const SEGMENT_SAMPLES: usize = 48;
/// An anchor's side in the editor, in logical pixels.
const ANCHOR_SIZE: f32 = 8.0;
/// A handle's radius.
const HANDLE_RADIUS: f32 = 3.0;
/// How near a press must be to an anchor or handle to grab it.
const HIT_RADIUS: f32 = 7.0;
/// The gap above and below the editor's plot, so anchors at the range's ends stay whole.
const EDITOR_INSET: f32 = 6.0;

/// The x a curve of `spec` is shown over: an envelope from 0 to half again past its last
/// anchor, at least [`MIN_EXTENT`]; a keyboard curve over every note.
pub(crate) fn extent(spec: &CurveSpec, curve: &InstrumentCurve) -> f64 {
    match spec.role {
        CurveRole::Envelope => {
            let last = curve.anchors.last().map_or(0.0, |a| a.x);
            (last * EXTENT_ROOM).clamp(MIN_EXTENT, MAX_ENVELOPE_SECONDS)
        }
        CurveRole::Key => MAX_NOTE,
    }
}

/// A tile of `spec`'s `curve`, under its caption if it has one: a press opens the editor on it.
pub(crate) fn tile<'a>(spec: CurveSpec, curve: InstrumentCurve) -> Element<'a, Message> {
    let name = spec.name.clone();
    let caption = (!spec.label.is_empty()).then(|| text(spec.label).size(12));
    let view = CurveEditorView {
        extent: extent(&spec, &curve),
        spec,
        curve,
        selected: None,
        dragging: false,
        editor: false,
    };
    let face = button(
        canvas_widget(view)
            .width(Length::Fixed(TILE_SIZE.width))
            .height(Length::Fixed(TILE_SIZE.height)),
    )
    .on_press(Message::Dialog(DialogMessage::OpenCurve(name)))
    .padding(0)
    .style(theme::bare);
    let face = tooltip(
        face,
        container(text("Edit curve").size(12))
            .padding([4, 8])
            .style(theme::popup),
        tooltip::Position::FollowCursor,
    );
    column![caption, face].spacing(4).into()
}

/// What the editor's gestures do, shown beneath it.
const EDITOR_HINT: &str = "Click to add an anchor, drag to move one, Delete to remove the \
     selected one. \u{2318}-click an anchor to hold there while the key is down, or to stop \
     holding. \u{2325}-drag a handle to break it from its partner.";

/// The editor on the curve `editing` shows, `width` wide: a heading with "Reset" and ×, the
/// curve over its axes, and a line on what the gestures do. Empty if the curve is gone.
pub(crate) fn editor<'a>(
    editing: &CurveEditing,
    state: &State,
    width: f32,
) -> Element<'a, Message> {
    let Some((spec, curve)) = editing.curve(state) else {
        return Space::new().into();
    };
    let title = match spec.label {
        "" => capitalised(&spec.group),
        label => format!("{} \u{2014} {label}", capitalised(&spec.group)),
    };
    let header = row![
        text(title).size(14),
        Space::new().width(Fill),
        button(text("Reset").size(12))
            .on_press(Message::Dialog(DialogMessage::ResetCurve))
            .style(theme::control_button(false)),
        button(text("\u{d7}").size(22))
            .on_press(Message::Dialog(DialogMessage::CloseCurve))
            .padding([0, 4])
            .style(theme::bare),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    let view = CurveEditorView {
        extent: editing
            .drag_extent()
            .unwrap_or_else(|| extent(&spec, &curve)),
        spec,
        curve,
        selected: editing.selected(),
        dragging: editing.is_dragging(),
        editor: true,
    };
    let plot = canvas_widget(view)
        .width(Length::Fixed(width))
        .height(Length::Fixed(EDITOR_HEIGHT));
    let hint = text(EDITOR_HINT).size(12).style(text::secondary);
    column![header, plot, hint]
        .spacing(8)
        .width(Length::Fixed(width))
        .into()
}

/// Where a curve's x and values lie on screen.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Mapping {
    /// The plot's left edge.
    left: f32,
    /// The plot's top edge.
    top: f32,
    /// The plot's width, the sustain gap included.
    width: f32,
    /// The plot's height.
    height: f32,
    /// What the curve is drawn over.
    role: CurveRole,
    /// The values from the bottom to the top.
    range: (f32, f32),
    /// The x at the right edge.
    extent: f64,
    /// The sustain anchor's x, after which the gap opens.
    sustain: Option<f64>,
    /// The gap's width.
    gap: f32,
}

impl Mapping {
    /// The width the x axis spans, the gap left out.
    fn span(&self) -> f32 {
        let gap = if self.sustain.is_some() {
            self.gap
        } else {
            0.0
        };
        (self.width - gap).max(1.0)
    }

    /// How far along the axis `x` lies, 0 at the left and 1 at the extent.
    fn fraction(&self, x: f64) -> f64 {
        match self.role {
            CurveRole::Envelope => (1.0 + x / KNEE).ln() / (1.0 + self.extent / KNEE).ln(),
            CurveRole::Key => x / self.extent,
        }
    }

    /// The x `fraction` of the way along the axis; the inverse of [`Mapping::fraction`].
    fn at_fraction(&self, fraction: f64) -> f64 {
        match self.role {
            CurveRole::Envelope => KNEE * ((1.0 + self.extent / KNEE).powf(fraction) - 1.0),
            CurveRole::Key => fraction * self.extent,
        }
    }

    /// The screen x of `x`, past the sustain gap if `after`.
    fn x(&self, x: f64, after: bool) -> f32 {
        let gap = if after && self.sustain.is_some() {
            self.gap
        } else {
            0.0
        };
        self.left + (self.fraction(x) * f64::from(self.span())) as f32 + gap
    }

    /// The x at screen x `px`: the sustain anchor's anywhere in its gap.
    fn x_value(&self, px: f32) -> f64 {
        let along = f64::from(px - self.left);
        let span = f64::from(self.span());
        match self.sustain {
            Some(sustain) => {
                let at = self.fraction(sustain) * span;
                if along <= at {
                    self.at_fraction(along / span)
                } else if along < at + f64::from(self.gap) {
                    sustain
                } else {
                    self.at_fraction((along - f64::from(self.gap)) / span)
                }
            }
            None => self.at_fraction(along / span),
        }
    }

    /// The screen y of `value`.
    fn y(&self, value: f64) -> f32 {
        let (min, max) = (f64::from(self.range.0), f64::from(self.range.1));
        self.top + ((1.0 - (value - min) / (max - min)) * f64::from(self.height)) as f32
    }

    /// The value at screen y `py`; not clamped.
    fn value(&self, py: f32) -> f32 {
        let (min, max) = self.range;
        min + (1.0 - (py - self.top) / self.height.max(1.0)) * (max - min)
    }

    /// Pixels per unit of x and per unit of value at `x`.
    fn scale_at(&self, x: f64) -> (f64, f64) {
        let step = match self.role {
            CurveRole::Envelope => (x * 1e-3).max(1e-6),
            CurveRole::Key => 1e-3,
        };
        let sx = f64::from(self.x(x + step, false) - self.x(x, false)) / step;
        let sy = f64::from(self.height) / f64::from(self.range.1 - self.range.0);
        (sx.abs().max(1e-9), sy)
    }
}

/// The canvas state: the modifiers held, which edit what a press or drag does.
#[derive(Default)]
pub(crate) struct CurveEditorState {
    modifiers: keyboard::Modifiers,
}

/// Draws an instrument curve; as the editor, a press adds an anchor or grabs one, ⌘ and a press
/// on an anchor sets or clears the sustain, and a drag from a grab moves it.
pub(crate) struct CurveEditorView {
    /// The curve's spec.
    pub spec: CurveSpec,
    /// The curve shown: the node's, or the live shape during a drag.
    pub curve: InstrumentCurve,
    /// The x shown across the width.
    pub extent: f64,
    /// The selected anchor, whose handles are shown.
    pub selected: Option<usize>,
    /// Whether a drag from this editor is under way, so pointer moves report where it is.
    pub dragging: bool,
    /// Whether this is the editor, with axes and gestures, rather than a tile.
    pub editor: bool,
}

impl CurveEditorView {
    /// The mapping onto a canvas of `size`.
    fn mapping(&self, size: Size) -> Mapping {
        let (left, top, width, height, gap) = if self.editor {
            (
                LEFT_GUTTER,
                EDITOR_INSET,
                size.width - LEFT_GUTTER - EDITOR_INSET,
                size.height - BOTTOM_GUTTER - 2.0 * EDITOR_INSET,
                EDITOR_GAP,
            )
        } else {
            (2.0, 3.0, size.width - 4.0, size.height - 6.0, TILE_GAP)
        };
        let sustain = match self.spec.role {
            CurveRole::Envelope => self
                .curve
                .sustain
                .and_then(|s| self.curve.anchors.get(s))
                .map(|a| a.x),
            CurveRole::Key => None,
        };
        Mapping {
            left,
            top,
            width: width.max(1.0),
            height: height.max(1.0),
            role: self.spec.role,
            range: (self.spec.range.min, self.spec.range.max),
            extent: self.extent.max(1e-3),
            sustain,
            gap,
        }
    }

    /// Whether anchor `i` lies past the sustain gap.
    fn after(&self, i: usize) -> bool {
        self.curve.sustain.is_some_and(|s| i > s)
    }

    /// Anchor `i` on screen.
    fn anchor(&self, m: &Mapping, i: usize, a: &Anchor) -> Point {
        Point::new(m.x(a.x, self.after(i)), m.y(f64::from(a.value)))
    }

    /// The handles of anchor `i` that shape a segment, on screen; an out-handle of the sustain
    /// anchor lies past the gap, with the segment it shapes.
    fn handles(&self, m: &Mapping, i: usize) -> Vec<(Grab, Point, Point)> {
        let Some(a) = self.curve.anchors.get(i) else {
            return Vec::new();
        };
        let mut handles = Vec::new();
        if i > 0 {
            let h = a.in_handle;
            let at = Point::new(
                m.x(a.x + h.dx, self.after(i)),
                m.y(f64::from(a.value + h.dy)),
            );
            handles.push((Grab::In(i), self.anchor(m, i, a), at));
        }
        if i + 1 < self.curve.anchors.len() {
            let h = a.out_handle;
            let after = self.curve.sustain.is_some_and(|s| i >= s);
            let from = Point::new(m.x(a.x, after), m.y(f64::from(a.value)));
            let at = Point::new(m.x(a.x + h.dx, after), m.y(f64::from(a.value + h.dy)));
            handles.push((Grab::Out(i), from, at));
        }
        handles
    }

    /// What a press at `at` catches: the selected anchor's handles first, then the nearest
    /// anchor, each within [`HIT_RADIUS`].
    fn hit(&self, m: &Mapping, at: Point) -> Option<Grab> {
        let near = |p: Point| p.distance(at) <= HIT_RADIUS;
        if let Some(selected) = self.selected
            && let Some((grab, _, _)) = self
                .handles(m, selected)
                .into_iter()
                .find(|(_, _, p)| near(*p))
        {
            return Some(grab);
        }
        self.curve
            .anchors
            .iter()
            .enumerate()
            .map(|(i, a)| (i, self.anchor(m, i, a).distance(at)))
            .filter(|(_, d)| *d <= HIT_RADIUS)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| Grab::Anchor(i))
    }

    /// The curve's outline: flat before its first anchor and after its last, Bézier between,
    /// and flat across the sustain gap.
    fn outline(&self, m: &Mapping) -> Path {
        let anchors = &self.curve.anchors;
        let right = m.left + m.width;
        Path::new(|path| {
            let (Some(first), Some(last)) = (anchors.first(), anchors.last()) else {
                return;
            };
            let start = self.anchor(m, 0, first);
            path.move_to(Point::new(m.left, start.y));
            path.line_to(start);
            for (k, pair) in anchors.windows(2).enumerate() {
                let (a, b) = (&pair[0], &pair[1]);
                let after = self.curve.sustain.is_some_and(|s| k >= s);
                let p0 = (a.x, f64::from(a.value));
                let p1 = (a.x + a.out_handle.dx, f64::from(a.value + a.out_handle.dy));
                let p2 = (b.x + b.in_handle.dx, f64::from(b.value + b.in_handle.dy));
                let p3 = (b.x, f64::from(b.value));
                path.line_to(Point::new(m.x(p0.0, after), m.y(p0.1)));
                for step in 1..=SEGMENT_SAMPLES {
                    let t = step as f64 / SEGMENT_SAMPLES as f64;
                    let u = 1.0 - t;
                    let (c0, c1, c2, c3) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
                    let x = c0 * p0.0 + c1 * p1.0 + c2 * p2.0 + c3 * p3.0;
                    let v = c0 * p0.1 + c1 * p1.1 + c2 * p2.1 + c3 * p3.1;
                    path.line_to(Point::new(m.x(x, after), m.y(v)));
                }
            }
            let end = self.anchor(m, anchors.len() - 1, last);
            let end = Point::new(m.x(last.x, m.sustain.is_some()), end.y);
            path.line_to(end);
            path.line_to(Point::new(right.max(end.x), end.y));
        })
    }

    /// The sustain gap, hatched, if the curve holds.
    fn draw_gap(&self, frame: &mut Frame, m: &Mapping, ink: Color) {
        let Some(sustain) = m.sustain else {
            return;
        };
        let (x0, x1) = (m.x(sustain, false), m.x(sustain, true));
        let bottom = m.top + m.height;
        frame.fill_rectangle(
            Point::new(x0, m.top),
            Size::new(x1 - x0, m.height),
            Color { a: 0.08, ..ink },
        );
        let stroke = Stroke::default()
            .with_color(Color { a: 0.35, ..ink })
            .with_width(1.0);
        // Lines rising to the right at 45°, clipped to the gap.
        let mut start = x0 - m.height;
        while start < x1 {
            let t0 = (x0 - start).max(0.0);
            let t1 = (x1 - start).min(m.height);
            if t0 < t1 {
                frame.stroke(
                    &Path::line(
                        Point::new(start + t0, bottom - t0),
                        Point::new(start + t1, bottom - t1),
                    ),
                    stroke,
                );
            }
            start += HATCH_STEP;
        }
    }

    /// The editor's grid lines and their labels.
    fn draw_axes(&self, frame: &mut Frame, m: &Mapping, ink: Color) {
        let line = Stroke::default()
            .with_color(Color { a: 0.15, ..ink })
            .with_width(1.0);
        let label = |frame: &mut Frame, content: String, position: Point, right: bool| {
            frame.fill_text(Text {
                content,
                position,
                color: Color { a: 0.75, ..ink },
                size: (LABEL_SIZE + 2.0).into(),
                align_x: if right {
                    iced::widget::text::Alignment::Right
                } else {
                    iced::widget::text::Alignment::Center
                },
                align_y: iced::alignment::Vertical::Center,
                ..Text::default()
            });
        };
        let right = m.left + m.width;
        for (value, text) in value_marks(&self.spec) {
            let y = m.y(f64::from(value));
            frame.stroke(
                &Path::line(Point::new(m.left, y), Point::new(right, y)),
                line,
            );
            label(frame, text, Point::new(m.left - 4.0, y), true);
        }
        let baseline = m.top + m.height + BOTTOM_GUTTER / 2.0 + 2.0;
        for (x, text) in x_marks(self.spec.role, m.extent) {
            // A mark past the sustain anchor is drawn past the gap.
            let after = m.sustain.is_some_and(|s| x > s);
            let px = m.x(x, after);
            frame.stroke(
                &Path::line(Point::new(px, m.top), Point::new(px, m.top + m.height)),
                line,
            );
            label(frame, text, Point::new(px, baseline), false);
        }
    }
}

/// Grid values on a curve's value axis, with labels in its unit.
fn value_marks(spec: &CurveSpec) -> Vec<(f32, String)> {
    let (min, max) = (spec.range.min, spec.range.max);
    let span = max - min;
    let step = [0.25_f32, 0.5, 1.0, 2.0, 6.0, 12.0, 24.0]
        .into_iter()
        .find(|step| span / step <= 8.0)
        .unwrap_or(span);
    let count = (span / step).round() as i32;
    (0..=count)
        .map(|k| {
            let value = min + k as f32 * step;
            let number = if step < 1.0 {
                format!("{value:.2}")
            } else {
                format!("{value:.0}")
            };
            let text = match spec.unit {
                "" => number,
                unit => format!("{number} {unit}"),
            };
            (value, text.replace('-', "\u{2212}"))
        })
        .collect()
}

/// Grid positions on a curve's x axis up to `extent`, with labels: times at 1, 3, 10, 30… ms
/// and s for an envelope, every C for a keyboard curve, labelled every other octave.
fn x_marks(role: CurveRole, extent: f64) -> Vec<(f64, String)> {
    match role {
        CurveRole::Envelope => {
            let mut marks = vec![(0.0, "0".to_owned())];
            for decade in [0.01, 0.1, 1.0, 10.0, 100.0] {
                for factor in [1.0, 3.0] {
                    let t: f64 = decade * factor;
                    if t <= extent {
                        let text = if t < 1.0 {
                            format!("{:.0} ms", t * 1000.0)
                        } else {
                            format!("{t:.0} s")
                        };
                        marks.push((t, text));
                    }
                }
            }
            marks
        }
        CurveRole::Key => (0..=10_u8)
            .filter(|octave| octave % 2 == 0)
            .map(|octave| {
                let pitch = octave * 12;
                (f64::from(pitch), pitch_name(pitch, &Key::Indefinite))
            })
            .collect(),
    }
}

impl Program<Message> for CurveEditorView {
    type State = CurveEditorState;

    fn update(
        &self,
        state: &mut CurveEditorState,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        if !self.editor {
            return None;
        }
        if let Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) = event {
            state.modifiers = *modifiers;
            return None;
        }
        let m = self.mapping(bounds.size());
        match event {
            Event::Mouse(mouse::Event::CursorMoved { .. }) if self.dragging => {
                // Anywhere in the window: a drag past the editor's edge clamps, not stops.
                let at = cursor.position()? - Vector::new(bounds.x, bounds.y);
                Some(canvas::Action::publish(Message::Dialog(
                    DialogMessage::CurveMove {
                        x: m.x_value(at.x),
                        value: m.value(at.y),
                        alt: state.modifiers.alt(),
                    },
                )))
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) if self.dragging => {
                Some(canvas::Action::publish(Message::Dialog(
                    DialogMessage::CurveRelease,
                )))
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let at = cursor.position_in(bounds)?;
                let hit = self.hit(&m, at);
                let x = m.x_value(at.x);
                let scale_x = match hit {
                    Some(Grab::Anchor(i) | Grab::In(i) | Grab::Out(i)) => {
                        self.curve.anchors.get(i).map_or(x, |a| a.x)
                    }
                    None => x,
                };
                let press = CurvePress {
                    x,
                    value: m.value(at.y),
                    hit,
                    scale: m.scale_at(scale_x),
                    extent: self.extent,
                    sustain: state.modifiers.command(),
                };
                Some(
                    canvas::Action::publish(Message::Dialog(DialogMessage::CurvePress(press)))
                        .and_capture(),
                )
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        _state: &CurveEditorState,
        renderer: &Renderer,
        theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let t = tokens(tone_of(theme));
        let size = bounds.size();
        let m = self.mapping(size);
        let mut frame = Frame::new(renderer, size);
        frame.fill_rectangle(
            Point::new(m.left, m.top),
            Size::new(m.width, m.height),
            t.lane,
        );
        if self.editor {
            self.draw_axes(&mut frame, &m, t.text);
        }
        self.draw_gap(&mut frame, &m, t.text);
        let width = if self.editor { 2.0 } else { 1.5 };
        frame.stroke(
            &self.outline(&m),
            Stroke::default().with_color(CONTROL).with_width(width),
        );
        if !self.editor {
            return vec![frame.into_geometry()];
        }
        let half = ANCHOR_SIZE / 2.0;
        for (i, a) in self.curve.anchors.iter().enumerate() {
            let at = self.anchor(&m, i, a);
            let corner = Point::new(at.x - half, at.y - half);
            let square = Size::new(ANCHOR_SIZE, ANCHOR_SIZE);
            if self.curve.sustain == Some(i) {
                // The sustain anchor is hollow, so it reads apart from the rest.
                frame.fill_rectangle(corner, square, t.lane);
                frame.stroke(
                    &Path::rectangle(corner, square),
                    Stroke::default().with_color(CONTROL).with_width(2.0),
                );
            } else {
                frame.fill_rectangle(corner, square, CONTROL);
            }
            if self.selected == Some(i) {
                let ring = Point::new(corner.x - 2.0, corner.y - 2.0);
                frame.stroke(
                    &Path::rectangle(ring, Size::new(ANCHOR_SIZE + 4.0, ANCHOR_SIZE + 4.0)),
                    Stroke::default().with_color(t.text).with_width(1.5),
                );
            }
        }
        if let Some(selected) = self.selected {
            for (_, from, at) in self.handles(&m, selected) {
                frame.stroke(
                    &Path::line(from, at),
                    Stroke::default().with_color(CONTROL).with_width(1.0),
                );
                frame.fill(&Path::circle(at, HANDLE_RADIUS), CONTROL);
            }
        }
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(
        &self,
        _state: &CurveEditorState,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if !self.editor {
            return match cursor.position_in(bounds) {
                Some(_) => mouse::Interaction::Pointer,
                None => mouse::Interaction::default(),
            };
        }
        let m = self.mapping(bounds.size());
        match cursor.position_in(bounds) {
            _ if self.dragging => mouse::Interaction::Grabbing,
            Some(at) if self.hit(&m, at).is_some() => mouse::Interaction::Grab,
            Some(_) => mouse::Interaction::Crosshair,
            None => mouse::Interaction::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn spec(kind: &str, name: &str) -> Result<CurveSpec, Box<dyn std::error::Error>> {
        crate::curve_editing::spec(kind, name).ok_or_else(|| format!("no {name}").into())
    }

    fn mapping(spec: &CurveSpec, curve: &InstrumentCurve) -> Mapping {
        CurveEditorView {
            spec: spec.clone(),
            curve: curve.clone(),
            extent: extent(spec, curve),
            selected: None,
            dragging: false,
            editor: true,
        }
        .mapping(Size::new(600.0, EDITOR_HEIGHT))
    }

    #[test]
    fn test_mapping_round_trips_either_side_of_the_sustain_gap() -> TestResult {
        let spec = spec("synth", "amp envelope")?;
        let curve = InstrumentCurve::lines(&[(0.0, -96.0), (0.1, 0.0), (1.0, -96.0)], Some(1));
        let m = mapping(&spec, &curve);
        for x in [0.0, 0.05, 0.5, 1.2] {
            let after = x > 0.1;
            assert!((m.x_value(m.x(x, after)) - x).abs() < 1e-6, "{x}");
        }
        // The gap holds the sustain anchor's time.
        let (x0, x1) = (m.x(0.1, false), m.x(0.1, true));
        assert!((x1 - x0 - EDITOR_GAP).abs() < 1e-4);
        assert_eq!(m.x_value((x0 + x1) / 2.0), 0.1);
        // The axis ends at the extent, the plot's right edge.
        assert!((m.x(m.extent, true) - (m.left + m.width)).abs() < 1e-3);
        assert!((m.value(m.y(-30.0)) - -30.0).abs() < 1e-3);
        Ok(())
    }

    #[test]
    fn test_extent_runs_past_the_last_anchor_and_keys_cover_every_note() -> TestResult {
        let spec = spec("synth", "amp envelope")?;
        let short = InstrumentCurve::lines(&[(0.0, -96.0), (0.1, 0.0)], None);
        assert_eq!(extent(&spec, &short), MIN_EXTENT);
        let long = InstrumentCurve::lines(&[(0.0, -96.0), (4.0, 0.0)], None);
        assert_eq!(extent(&spec, &long), 6.0);
        let key = spec_key()?;
        assert_eq!(extent(&key, &key.default), MAX_NOTE);
        Ok(())
    }

    fn spec_key() -> Result<CurveSpec, Box<dyn std::error::Error>> {
        spec("fm", "op 1 key rate")
    }

    #[test]
    fn test_marks_label_units_times_and_notes() -> TestResult {
        let amp = value_marks(&spec("synth", "amp envelope")?);
        assert_eq!(amp.first().map(|m| m.1.as_str()), Some("\u{2212}96 dB"));
        assert_eq!(amp.last().map(|m| m.1.as_str()), Some("0 dB"));
        let rate = value_marks(&spec_key()?);
        assert_eq!(rate.len(), 7);
        let times = x_marks(CurveRole::Envelope, 0.5);
        let labels: Vec<&str> = times.iter().map(|m| m.1.as_str()).collect();
        assert_eq!(labels, ["0", "10 ms", "30 ms", "100 ms", "300 ms"]);
        let notes = x_marks(CurveRole::Key, MAX_NOTE);
        assert_eq!(notes.first().map(|m| m.1.as_str()), Some("C-1"));
        assert_eq!(notes.get(3).map(|m| m.1.as_str()), Some("C5"));
        Ok(())
    }

    #[test]
    fn test_hit_finds_anchors_and_the_selected_ones_handles() -> TestResult {
        let spec = spec("synth", "amp envelope")?;
        let curve = InstrumentCurve::lines(&[(0.0, -96.0), (0.1, 0.0), (1.0, -96.0)], Some(1));
        let mut view = CurveEditorView {
            spec: spec.clone(),
            curve: curve.clone(),
            extent: extent(&spec, &curve),
            selected: None,
            dragging: false,
            editor: true,
        };
        let m = view.mapping(Size::new(600.0, EDITOR_HEIGHT));
        let release = view.anchor(&m, 2, &curve.anchors[2]);
        assert_eq!(view.hit(&m, release), Some(Grab::Anchor(2)));
        assert_eq!(view.hit(&m, Point::new(release.x - 40.0, 0.0)), None);
        view.selected = Some(1);
        let handles = view.handles(&m, 1);
        let (grab, _, at) = handles.last().ok_or("no handles")?;
        assert_eq!(*grab, Grab::Out(1));
        // The sustain anchor's out-handle lies past the gap.
        assert!(at.x > m.x(0.1, true));
        assert_eq!(view.hit(&m, *at), Some(Grab::Out(1)));
        Ok(())
    }
}
