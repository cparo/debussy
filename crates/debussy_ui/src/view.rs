//! Drawing the window: the top bar; the track pane, divider, port gutter and patch board
//! scrolling together; the bottom bar; and any open menu floated over them
//! (`docs/architecture/user-interface.md` "Layout").

use std::sync::LazyLock;

use audio_buffers::Layout;
use iced::widget::{
    Space, button, canvas, column, container, mouse_area, opaque, pick_list, pin, progress_bar,
    responsive, row, rule, scrollable, slider, stack, svg, text, text_input, tooltip,
};
use iced::{Alignment, Element, Fill, Length, Padding, Size};
use project_model::notation::note_label;
use project_model::{CurveId, Endpoint, NodeKind, SAMPLER_KIND, Side, TrackId, TrackKind};

use crate::app::{App, Message, NewNode, PaneRow, Renaming};
use crate::click::{COUNT_IN_BARS, format_bpm};
use crate::curve_lane::CurveLaneView;
use crate::effect_display::{DisplayKind, display_area};
use crate::icon::Icon;
use crate::menu::{Entry, MENU_WIDTH, Menu, burger, dropdown, gap};
use crate::midi_edit::KEY_DIALOG_WIDTH;
use crate::node_dialog::DialogMessage;
use crate::patch_board::{
    BoardView, Divider, GUTTER_WIDTH, GutterView, PIN_RADIUS, Selection, gutter_pin_x,
};
use crate::recording::METER_FLOOR_DB;
use crate::services::{MAX_CLICK_LEVEL_DB, MIN_CLICK_LEVEL_DB};
use crate::theme::{self, Accent, Place, Tone};
use crate::transport::PositionBar;
use crate::waveform::{CursorView, Display, GridView, LaneView, NoteTip};

/// The height of one channel's lane, in logical pixels.
pub(crate) const LANE_HEIGHT: f32 = 128.0;
/// The height of a track's header.
pub(crate) const HEADER_HEIGHT: f32 = 26.0;
/// The height of the top and bottom bars.
const BAR_HEIGHT: f32 = 56.0;
/// The divider's width.
const DIVIDER_WIDTH: f32 = 6.0;
/// The space below the tracks holding the "+" button.
const ADD_AREA: f32 = 76.0;
/// The size of the "+" buttons.
const ADD_BUTTON: f32 = 44.0;
/// The gap between the window's main parts.
const SPACING: f32 = 2.0;
/// The logo's height in the top bar; its width follows from the artwork.
const LOGO_HEIGHT: f32 = 44.0;
/// The logo artwork (`docs/architecture/user-interface.md` "Icons"), parsed once.
static LOGO: LazyLock<svg::Handle> = LazyLock::new(|| {
    svg::Handle::from_memory(include_bytes!("../assets/icons/debussy.svg").as_slice())
});
/// The padding inside a node's dialog.
const DIALOG_PADDING: f32 = 12.0;
/// The space kept clear at the right and bottom of a node dialog's body for its vertical and
/// horizontal scrollbars: the scrollbar's default width and a gap.
const BODY_SCROLLBAR_ROOM: f32 = 14.0;
/// The id of the track or curve name being edited, to focus it.
pub(crate) const RENAME_INPUT: &str = "rename-track";

/// The size of a toolbar button's icon, and of the project name's text, in logical pixels.
const ICON_SIZE: f32 = 16.0;
/// A toolbar button's text size.
pub(crate) const TOOL_TEXT: f32 = 13.0;
/// The width of the playhead time beside the position bar: room for "00:00:00.000".
const TIME_WIDTH: f32 = 100.0;
/// The tempo field's width in the bottom bar.
const TEMPO_WIDTH: f32 = 64.0;
/// The meter pickers' width each.
const METER_WIDTH: f32 = 56.0;
/// Where the click dialog opens from the window's left edge: about over the click button.
const CLICK_DIALOG_X: f32 = 370.0;
/// The quantize dialog's left edge, under the edit buttons in the top bar.
const QUANTIZE_DIALOG_X: f32 = 420.0;
/// The click dialog's width.
const CLICK_DIALOG_WIDTH: f32 = 290.0;
/// The click dialog's height, to open it above the bottom bar.
const CLICK_DIALOG_HEIGHT: f32 = 390.0;
/// The height of one item in a dropdown menu, to open the device menu above the bottom bar.
const MENU_ITEM_HEIGHT: f32 = 27.0;

/// What a toolbar button shows: a text label or an icon.
#[derive(Clone, Copy)]
pub(crate) enum Face<'a> {
    /// A text label.
    Label(&'a str),
    /// An icon, named in a tooltip.
    Icon(Icon),
}

/// `content` at `size`, read-only but selectable, so it can be copied with ⌘C: for errors the
/// user may want to pass on.
pub(crate) fn selectable<'a>(content: &str, size: f32) -> Element<'a, Message> {
    text_input("", content)
        .size(size)
        .padding(0)
        .style(theme::plain_text)
        .into()
}

/// A button in a bar showing `face`, sending `message` if there is one.
pub(crate) fn tool<'a>(
    face: Face<'a>,
    message: Option<Message>,
    selected: bool,
) -> Element<'a, Message> {
    button_at(face, message, selected, Place::Alone)
}

/// A [`toggle_button`]'s padding, vertical then horizontal.
pub(crate) const TOGGLE_PADDING: [f32; 2] = [8.0, 12.0];

/// A text button labelled `label` (owned, unlike [`Face::Label`]) that sends `message`, lit
/// when `selected`, styled as [`tool`]'s labels and filling its width. `in_group` gives it,
/// while unlit, the pick lists' background ([`theme::group_toggle`]).
pub(crate) fn toggle_button<'a>(
    label: String,
    message: Message,
    selected: bool,
    in_group: bool,
) -> Element<'a, Message> {
    let face = button(text(label).size(TOOL_TEXT).center().width(Length::Fill))
        .on_press(message)
        .padding(TOGGLE_PADDING)
        .width(Length::Fill);
    if in_group {
        face.style(theme::group_toggle(selected)).into()
    } else {
        face.style(theme::accent_style(
            selected,
            Place::Alone,
            true,
            Accent::Audio,
        ))
        .into()
    }
}

/// A toolbar button styled for `place`.
fn button_at<'a>(
    face: Face<'a>,
    message: Option<Message>,
    selected: bool,
    place: Place,
) -> Element<'a, Message> {
    let enabled = message.is_some();
    // Record is lit red, its dot red until it is (`docs/architecture/user-interface.md` "Icons").
    let accent = match face {
        Face::Icon(Icon::Record) => Accent::Record,
        _ => Accent::Audio,
    };
    let content: Element<'a, Message> = match face {
        Face::Label(label) => text(label).size(TOOL_TEXT).center().into(),
        Face::Icon(Icon::Record) => svg(Icon::Record.handle())
            .width(ICON_SIZE)
            .height(ICON_SIZE)
            .style(theme::record_icon(selected, enabled))
            .into(),
        Face::Icon(icon) => svg(icon.handle())
            .width(ICON_SIZE)
            .height(ICON_SIZE)
            .style(theme::tool_icon(selected, enabled))
            .into(),
    };
    // An icon is padded to the height of a text label, so mixed strips line up.
    let vertical = match face {
        Face::Label(_) => 8.0,
        Face::Icon(_) => 8.0 + (TOOL_TEXT * 1.3 - ICON_SIZE) / 2.0,
    };
    let face_button = button(content)
        .on_press_maybe(message)
        .padding([vertical, 12.0])
        .style(theme::accent_style(
            selected,
            place,
            matches!(face, Face::Label(_)),
            accent,
        ));
    match face {
        Face::Label(_) => face_button.into(),
        Face::Icon(icon) => tooltip(
            face_button,
            container(text(icon.name()).size(TOOL_TEXT))
                .padding([4, 8])
                .style(theme::popup),
            tooltip::Position::FollowCursor,
        )
        .into(),
    }
}

/// A small toggle for a track header, labelled `label`, lit with `accent` when `selected`.
fn chip<'a>(
    label: &'a str,
    message: Option<Message>,
    selected: bool,
    accent: Accent,
) -> Element<'a, Message> {
    button(text(label).size(12).center())
        .on_press_maybe(message)
        .padding([1, 6])
        .style(theme::accent_style(selected, Place::Alone, true, accent))
        .into()
}

/// An armed track's input meter: one bar per channel, left above right, from
/// [`METER_FLOOR_DB`] to 0 dBFS, red from −1 dBFS.
fn input_meter<'a>(levels: &[f32]) -> Element<'a, Message> {
    let girth = if levels.len() > 1 { 4.0 } else { 8.0 };
    let bars = levels.iter().map(|&level| {
        let clipping = level >= -1.0;
        progress_bar(METER_FLOOR_DB..=0.0, level)
            .length(Length::Fixed(64.0))
            .girth(Length::Fixed(girth))
            .style(move |theme: &iced::Theme| {
                if clipping {
                    iced::widget::progress_bar::danger(theme)
                } else {
                    iced::widget::progress_bar::success(theme)
                }
            })
            .into()
    });
    column(bars).spacing(1).into()
}

/// An armed MIDI track's activity light: lit while messages arrive.
fn midi_activity<'a>(lit: bool) -> Element<'a, Message> {
    container(Space::new())
        .width(Length::Fixed(8.0))
        .height(Length::Fixed(8.0))
        .style(move |theme: &iced::Theme| {
            let palette = theme.extended_palette();
            let color = if lit {
                palette.success.base.color
            } else {
                palette.background.strong.color
            };
            container::Style {
                background: Some(color.into()),
                border: iced::Border {
                    radius: 4.0.into(),
                    ..iced::Border::default()
                },
                ..container::Style::default()
            }
        })
        .into()
}

/// Buttons side by side as one strip, each a `(face, message, selected)` as for [`tool`].
pub(crate) fn group<'a>(buttons: Vec<(Face<'a>, Option<Message>, bool)>) -> Element<'a, Message> {
    if let [(face, message, selected)] = buttons.as_slice() {
        return tool(*face, message.clone(), *selected);
    }
    let last = buttons.len().saturating_sub(1);
    let faces = buttons
        .into_iter()
        .enumerate()
        .map(|(i, (face, message, selected))| {
            let place = match i {
                0 => Place::First,
                i if i == last => Place::Last,
                _ => Place::Middle,
            };
            button_at(face, message, selected, place)
        });
    container(row(faces).spacing(1))
        .padding(1)
        .style(theme::strip)
        .into()
}

impl App {
    /// The whole window.
    pub fn view(&self) -> Element<'_, Message> {
        responsive(move |size| self.window(size)).into()
    }

    /// The track pane's width in a window `width` wide.
    fn track_pane_width(&self, width: f32) -> f32 {
        (width * self.split() - DIVIDER_WIDTH / 2.0).max(0.0)
    }

    fn window(&self, size: Size) -> Element<'_, Message> {
        let base = column![self.top_bar(), self.body(size), self.bottom_bar()]
            .spacing(SPACING)
            .height(Fill);
        let base = container(base)
            .width(Fill)
            .height(Fill)
            .style(|t: &iced::Theme| container::Style {
                background: Some(theme::tokens(theme::tone_of(t)).line.into()),
                ..container::Style::default()
            });
        let base: Element<'_, Message> = match self.menu {
            None => base.into(),
            Some(menu) => {
                let (x, y) = self.menu_position(menu, size);
                stack![
                    base,
                    mouse_area(Space::new().width(Fill).height(Fill)).on_press(Message::CloseMenu),
                    pin(self.menu_entries(menu)).x(x).y(y),
                ]
                .into()
            }
        };
        if let Some(alert) = &self.alert {
            return stack![
                base,
                // A press outside the alert dismisses it, as OK does.
                mouse_area(
                    container(opaque(alert.view()))
                        .center(Fill)
                        .style(theme::scrim)
                )
                .on_press(Message::DismissAlert),
            ]
            .into();
        }
        match &self.export_dialog {
            None => base,
            Some(dialog) => stack![
                base,
                // A press outside the MP3 bit rate dialog cancels it.
                mouse_area(
                    container(opaque(dialog.view()))
                        .center(Fill)
                        .style(theme::scrim)
                )
                .on_press(Message::CancelExport),
            ]
            .into(),
        }
    }

    fn top_bar(&self) -> Element<'_, Message> {
        let playing = self.engine().is_playing();
        let selected = self.selected_range().is_some();
        let display = self.display();
        let logo = svg(LOGO.clone())
            .width(Length::Shrink)
            .height(LOGO_HEIGHT)
            .style(theme::logo);
        let bar = row![
            logo,
            gap(16.0),
            group(vec![
                (
                    Face::Icon(Icon::Waveform),
                    Some(Message::SetDisplay(Display::Waveform)),
                    display == Display::Waveform
                ),
                (
                    Face::Icon(Icon::Spectrogram),
                    Some(Message::SetDisplay(Display::Spectrogram)),
                    display == Display::Spectrogram
                ),
            ]),
            gap(4.0),
            tool(
                Face::Icon(Icon::Grid),
                Some(Message::SetGrid(!self.grid())),
                self.grid()
            ),
            gap(16.0),
            group(vec![
                (
                    Face::Icon(Icon::Undo),
                    (!playing && self.session().can_undo()).then_some(Message::Undo),
                    false
                ),
                (
                    Face::Icon(Icon::Redo),
                    (!playing && self.session().can_redo()).then_some(Message::Redo),
                    false
                ),
            ]),
            gap(16.0),
            group(vec![
                (
                    Face::Icon(Icon::Cut),
                    (!playing && selected).then_some(Message::Cut),
                    false
                ),
                (
                    Face::Icon(Icon::Copy),
                    selected.then_some(Message::Copy),
                    false
                ),
                (
                    Face::Icon(Icon::Paste),
                    (!playing && self.clipboard().is_some() && self.paste_target().is_some())
                        .then_some(Message::Paste),
                    false
                ),
            ]),
            gap(4.0),
            tool(
                Face::Icon(Icon::Quantize),
                self.can_quantize()
                    .then_some(Message::OpenMenu(Menu::Quantize)),
                self.menu == Some(Menu::Quantize)
            ),
            gap(16.0),
            group(vec![
                (
                    Face::Label("−"),
                    self.can_zoom_out().then_some(Message::ZoomOut),
                    false
                ),
                (Face::Label("+"), Some(Message::ZoomIn), false),
            ]),
            Space::new().width(Fill),
            text(self.project_name.clone()).size(ICON_SIZE),
            gap(16.0),
            self.tone_toggle(),
            burger(Menu::App, ICON_SIZE, 8.0),
        ]
        .spacing(4)
        .align_y(Alignment::Center);
        container(bar)
            .padding([0, 12])
            .height(Length::Fixed(BAR_HEIGHT))
            .width(Fill)
            .center_y(Length::Fixed(BAR_HEIGHT))
            .style(theme::chrome)
            .into()
    }

    /// The light/dark toggle: the icon of the tone it switches to, in the accent, with no button
    /// face or outline.
    fn tone_toggle(&self) -> Element<'_, Message> {
        let icon = match self.tone() {
            Tone::Light => Icon::Dark,
            Tone::Dark => Icon::Light,
        };
        let face = button(
            svg(icon.handle())
                .width(ICON_SIZE)
                .height(ICON_SIZE)
                .style(theme::accent_icon),
        )
        .on_press(Message::ToggleTone)
        .padding(8)
        .style(theme::flat);
        tooltip(
            face,
            container(text(icon.name()).size(TOOL_TEXT))
                .padding([4, 8])
                .style(theme::popup),
            tooltip::Position::FollowCursor,
        )
        .into()
    }

    fn bottom_bar(&self) -> Element<'_, Message> {
        let engine = self.engine();
        let playing = engine.is_playing();
        let mono = engine.mono();
        let position = canvas(PositionBar {
            playhead: engine.playhead(),
            start: self.view_start(),
            span: self.view_span(),
            length: self.timeline_length(),
        })
        .width(Fill)
        .height(Length::Fixed(24.0));
        let mut bar = row![
            // Changing device is refused while playing, with a notice.
            tool(
                Face::Icon(Icon::Device),
                Some(Message::OpenMenu(Menu::Device)),
                self.menu == Some(Menu::Device)
            ),
            gap(16.0),
            group(vec![
                (Face::Label("Mono"), Some(Message::SetMono(true)), mono),
                (Face::Label("Stereo"), Some(Message::SetMono(false)), !mono),
            ]),
            gap(16.0),
            group(vec![
                if playing {
                    (Face::Icon(Icon::Pause), Some(Message::Pause), false)
                } else {
                    (Face::Icon(Icon::Play), Some(Message::Play), false)
                },
                (Face::Icon(Icon::Stop), Some(Message::Stop), false),
                (
                    Face::Icon(Icon::Record),
                    self.can_record().then_some(Message::Record),
                    self.is_recording()
                ),
            ]),
            gap(16.0),
            tool(
                Face::Icon(Icon::Click),
                Some(Message::OpenMenu(Menu::Click)),
                self.engine().click_on()
            ),
            gap(16.0),
            position,
            gap(12.0),
            // A fixed width, so the position bar beside it does not move as the digits change.
            text(self.playhead_time())
                .size(14)
                .width(Length::Fixed(TIME_WIDTH)),
        ]
        .spacing(4)
        .align_y(Alignment::Center);
        let status = if self.is_counting_in() {
            Some("Count-in")
        } else {
            self.status()
        };
        if let Some(status) = status {
            bar = bar.push(gap(12.0)).push(selectable(status, 13.0));
        }
        container(bar)
            .padding([0, 12])
            .width(Fill)
            .center_y(Length::Fixed(BAR_HEIGHT))
            .style(theme::chrome)
            .into()
    }

    /// The click dialog: the click on or off, the tempo and meter, the sound and level, and the
    /// count-in before recording. Its controls leave it open; a click elsewhere closes it.
    fn click_dialog(&self) -> Element<'_, Message> {
        let playing = self.engine().is_playing();
        let click_on = self.engine().click_on();
        let tempo = self.session().state().tempo;
        let preferences = self.click.preferences;
        let tempo_text = self
            .click
            .tempo_text
            .clone()
            .unwrap_or_else(|| format_bpm(tempo.bpm));
        let beats: Vec<u8> = (1..=project_model::tempo::MAX_BEATS_PER_BAR).collect();
        let label = |s: String| text(s).size(TOOL_TEXT);
        let line = |name: &'static str, control: Element<'static, Message>| {
            row![label(name.to_owned()), Space::new().width(Fill), control]
                .spacing(6)
                .align_y(Alignment::Center)
        };
        let sounds = engine_bridge::ClickSound::ALL
            .into_iter()
            .map(|sound| {
                (
                    Face::Label(sound.name()),
                    Some(Message::SetClickSound(sound)),
                    sound == preferences.sound,
                )
            })
            .collect();
        let count_ins = COUNT_IN_BARS
            .into_iter()
            .map(|bars| {
                let name = match bars {
                    0 => "Off",
                    1 => "1 bar",
                    _ => "2 bars",
                };
                (
                    Face::Label(name),
                    Some(Message::SetCountIn(bars)),
                    bars == self.click.count_in_bars,
                )
            })
            .collect();
        // Changing the tempo or meter is refused while playing, with a notice.
        let tempo_row = row![
            text_input("BPM", &tempo_text)
                .on_input_maybe((!playing).then_some(Message::TempoText))
                .on_submit(Message::CommitTempo)
                .size(TOOL_TEXT)
                .width(Length::Fixed(TEMPO_WIDTH)),
            label("BPM".to_owned()),
        ]
        .spacing(6)
        .align_y(Alignment::Center);
        let meter_row = row![
            pick_list(beats, Some(tempo.beats_per_bar), Message::SetBeatsPerBar)
                .text_size(TOOL_TEXT)
                .width(Length::Fixed(METER_WIDTH)),
            label("/".to_owned()),
            pick_list(
                project_model::tempo::BEAT_UNITS.to_vec(),
                Some(tempo.beat_unit),
                Message::SetBeatUnit
            )
            .text_size(TOOL_TEXT)
            .width(Length::Fixed(METER_WIDTH)),
        ]
        .spacing(6)
        .align_y(Alignment::Center);
        let body = column![
            line(
                "Click",
                group(vec![
                    (
                        Face::Label("Off"),
                        Some(Message::SetClick(false)),
                        !click_on
                    ),
                    (Face::Label("On"), Some(Message::SetClick(true)), click_on),
                ])
            ),
            line("Tempo", tempo_row.into()),
            line("Meter", meter_row.into()),
            column![label("Sound".to_owned()), group(sounds)].spacing(6),
            column![
                label(format!("Level {:+.1} dB", preferences.level_db)),
                slider(
                    MIN_CLICK_LEVEL_DB..=MAX_CLICK_LEVEL_DB,
                    preferences.level_db,
                    Message::ClickLevel
                )
                .step(0.5_f32)
                .on_release(Message::ReleaseClickLevel),
            ]
            .spacing(6),
            column![
                label("Count-in before recording".to_owned()),
                group(count_ins)
            ]
            .spacing(6),
        ]
        .spacing(14);
        // Opaque, so a press on the dialog's background does not close it.
        opaque(
            container(body)
                .padding(12)
                .width(Length::Fixed(CLICK_DIALOG_WIDTH))
                .style(theme::popup),
        )
    }

    /// The device menu: the devices present, the one in use ticked.
    fn device_menu(&self) -> Vec<Entry> {
        let (choices, current) = &self.devices;
        if choices.is_empty() {
            return vec![Entry::item("No audio device", None)];
        }
        choices
            .iter()
            .map(|choice| {
                let tick = if Some(&choice.id) == current.as_ref() {
                    "✓ "
                } else {
                    "    "
                };
                Entry::item(
                    format!("{tick}{}", choice.name),
                    Some(Message::Device(choice.clone())),
                )
            })
            .collect()
    }

    /// The track pane, divider, gutter and board, scrolling together under one scrollbar.
    fn body(&self, size: Size) -> Element<'_, Message> {
        let viewport = (size.height - 2.0 * BAR_HEIGHT - 2.0 * SPACING).max(0.0);
        let tracks_width = self.track_pane_width(size.width);
        let board_width = (size.width - tracks_width - DIVIDER_WIDTH - GUTTER_WIDTH).max(0.0);
        let board = self.board(Size::new(board_width, viewport));
        let height = viewport
            .max(self.tracks_height() + ADD_AREA)
            .max(board.size.height);
        let gutter: Vec<(crate::patch_board::Pin, f32)> = board
            .pins
            .iter()
            .filter(|(p, _)| matches!(p.endpoint, Endpoint::Track(_) | Endpoint::Curve(_)))
            .map(|(p, at)| (*p, at.y))
            .collect();
        // Each gutter pin's name shows on hover; the tip's anchor captures nothing, so a press
        // still reaches the gutter and starts a wire.
        let mut gutter_layers = stack![
            canvas(GutterView(gutter.clone()))
                .width(Length::Fixed(GUTTER_WIDTH))
                .height(Length::Fixed(height))
        ];
        for (p, y) in &gutter {
            let name = match p.endpoint {
                Endpoint::Track(track) => self.port_name(track, p.side),
                Endpoint::Curve(curve) => {
                    self.session().state().curve(curve).map(|c| c.name.clone())
                }
                _ => None,
            };
            let Some(name) = name else {
                continue;
            };
            let anchor = tooltip(
                Space::new()
                    .width(Length::Fixed(2.0 * PIN_RADIUS))
                    .height(Length::Fixed(2.0 * PIN_RADIUS)),
                container(text(name).size(TOOL_TEXT))
                    .padding([4, 8])
                    .style(theme::popup),
                tooltip::Position::Right,
            );
            gutter_layers =
                gutter_layers.push(pin(anchor).x(gutter_pin_x() - PIN_RADIUS).y(y - PIN_RADIUS));
        }
        let board_size = board.size;
        let content = row![
            container(self.track_pane())
                .width(Length::Fixed(tracks_width))
                .height(Length::Fixed(height))
                .style(theme::pane),
            canvas(Divider {
                window_width: size.width
            })
            .width(Length::Fixed(DIVIDER_WIDTH))
            .height(Length::Fixed(height)),
            gutter_layers,
            scrollable(
                canvas(BoardView {
                    board,
                    selection: self.selection,
                    wiring: self.wiring,
                    rewiring: self.rewiring.map(|(id, _)| id),
                    missing: self.missing_midi_outs(),
                })
                .width(Length::Fixed(board_size.width))
                .height(Length::Fixed(height)),
            )
            .direction(scrollable::Direction::Horizontal(
                scrollable::Scrollbar::default(),
            ))
            .width(Fill),
        ];
        // The pane colour behind the row hides the seam where the gutter and board meet at a
        // fractional x.
        let scrolling = scrollable(container(content).style(theme::pane))
            .on_scroll(|viewport| Message::Scrolled(viewport.absolute_offset().y))
            .width(Fill)
            .height(Fill);
        // The node menu's "+" stays at the board's top right, clear of the scrollbar.
        let add = button(text("+").size(24).center())
            .on_press(Message::OpenMenu(Menu::AddNode))
            .width(Length::Fixed(ADD_BUTTON))
            .height(Length::Fixed(ADD_BUTTON))
            .style(theme::tool(false, Place::Alone));
        let mut layers = stack![
            scrolling,
            pin(add).x(size.width - ADD_BUTTON - 24.0).y(12.0)
        ];
        if let Some(dialog) = self.node_dialog(Size::new(tracks_width, viewport)) {
            layers = layers.push(pin(opaque(dialog)));
        }
        layers.into()
    }

    /// The selected node's dialog, `size` big, covering the track pane; its body scrolls under a
    /// fixed header.
    /// What a dialog's display area is drawn for: the tone, the project's rate and tempo, and
    /// the window's scale.
    fn display_settings(&self) -> crate::effect_display::DisplaySettings {
        crate::effect_display::DisplaySettings {
            tone: self.tone(),
            sample_rate: self.sample_rate(),
            frames_per_whole_note: self
                .session()
                .state()
                .tempo
                .frames_per_whole_note(self.sample_rate()),
            scale: self.scale_factor(),
        }
    }

    fn node_dialog(&self, size: Size) -> Option<Element<'_, Message>> {
        let Some(Selection::Node(id)) = self.selection() else {
            return None;
        };
        let node = self.session().state().node(id)?;
        let header = row![
            text(crate::patch_board::title(&node.kind)).size(18),
            Space::new().width(Fill),
            button(text("×").size(22))
                .on_press(Message::Select(None))
                .padding([0, 4])
                .style(theme::bare),
        ]
        .align_y(Alignment::Center);
        // The body's window: the dialog less its padding and the room kept for the scrollbars.
        let window = (size.width - 2.0 * DIALOG_PADDING - BODY_SCROLLBAR_ROOM).max(0.0);
        let body: Element<'_, Message> = match &node.kind {
            NodeKind::Mixer { channels, .. } => match self.parameters(id) {
                Some(parameters) => self.mixer_panel(&parameters, *channels),
                None => Space::new().into(),
            },
            NodeKind::FeedbackDelay { seconds, .. } => {
                let typed = match &self.node_text {
                    Some((node, typed)) if *node == id => typed.clone(),
                    _ => format!("{seconds}"),
                };
                row![
                    text("Time (seconds)").size(14),
                    text_input("0.25", &typed)
                        .on_input(move |t| Message::NodeText(id, t))
                        .on_submit(Message::CommitNodeText)
                        .width(Length::Fixed(100.0)),
                ]
                .spacing(10)
                .align_y(Alignment::Center)
                .into()
            }
            NodeKind::Instrument { kind, zones, .. } if kind == SAMPLER_KIND => {
                let notation = crate::sampler_zones::notation(self.session().state(), id);
                let stopped = !self.engine().is_playing();
                let zones = crate::sampler_zones::zone_panel(id, zones, &notation, stopped);
                match self.parameters(id) {
                    Some(parameters) => column![
                        zones,
                        crate::effect_panel::effect_panel(&parameters, &node.kind, self.focus())
                    ]
                    .spacing(16)
                    .into(),
                    None => zones,
                }
            }
            // The curve editor, when open, takes the controls' place.
            NodeKind::Instrument { .. } if self.curve_editing().is_some() => {
                self.curve_editing().map_or_else(
                    || Space::new().into(),
                    |editing| crate::curve_editor::editor(editing, self.session().state(), window),
                )
            }
            NodeKind::Effect { .. } | NodeKind::Instrument { .. } => match self.parameters(id) {
                Some(parameters) => {
                    crate::effect_panel::effect_panel(&parameters, &node.kind, self.focus())
                }
                None => Space::new().into(),
            },
            NodeKind::Bus(_) => Space::new().into(),
            NodeKind::MidiOut { port, name } => self.midi_out_panel(id, port, name),
        };
        // The body scrolls both ways in a window filling the rest of the dialog, its scrollbars,
        // when needed, along the window's right and bottom edges. It is at least as wide as the
        // window, so rows that fill their width (a sampler's zones) span it; room on its right
        // and bottom for the scrollbars, which float over it, keeps them off the last controls.
        let body = column![body, Space::new().width(Length::Fixed(window))];
        let body = container(body).padding(Padding {
            right: BODY_SCROLLBAR_ROOM,
            bottom: BODY_SCROLLBAR_ROOM,
            ..Padding::ZERO
        });
        // An effect's or instrument's display stays fixed at the full dialog width, above a
        // black line; only the controls beneath it scroll.
        // While a curve is dragged, the display plays its live shape.
        let shown_curves = match (&node.kind, self.curve_editing()) {
            (NodeKind::Instrument { curves, .. }, Some(editing)) => {
                Some(editing.shown_curves(curves))
            }
            _ => None,
        };
        let shown_kind = match (&node.kind, &shown_curves) {
            (NodeKind::Instrument { kind, .. }, Some(curves)) => {
                Some(DisplayKind::Instrument(kind, curves))
            }
            _ => DisplayKind::of(&node.kind),
        };
        let display = shown_kind
            .zip(self.parameters(id))
            .map(|(kind, parameters)| {
                display_area(kind, &parameters.values(), self.display_settings())
            });
        let body = scrollable(body)
            .direction(scrollable::Direction::Both {
                vertical: scrollable::Scrollbar::default(),
                horizontal: scrollable::Scrollbar::default(),
            })
            .width(Fill)
            .height(Fill);
        let content = match display {
            Some(display) => column![
                header,
                display,
                rule::horizontal(1).style(theme::black_rule),
                body
            ],
            None => column![header, body],
        };
        let dialog = container(content.spacing(12))
            .padding(DIALOG_PADDING)
            .width(Length::Fixed(size.width))
            .height(Length::Fixed(size.height))
            .style(theme::panel);
        // A press on the dialog's background, not on a control, takes the keyboard focus away.
        Some(
            mouse_area(dialog)
                .on_press(Message::Dialog(DialogMessage::SetFocus(None)))
                .into(),
        )
    }

    /// A track port's name: the track's, with " L" or " R" for one side of a stereo port.
    fn port_name(&self, track: TrackId, side: Option<Side>) -> Option<String> {
        let name = &self.session().state().track(track)?.name;
        Some(match side {
            Some(Side::Left) => format!("{name} L"),
            Some(Side::Right) => format!("{name} R"),
            None => name.clone(),
        })
    }

    fn track_pane(&self) -> Element<'_, Message> {
        let cursor = self.playhead_fraction();
        let (start, span) = (self.view_start(), self.view_span());
        let selected = self.selected_range();
        let dragging = self.is_selecting();
        let grid = self.grid().then(|| GridView {
            tempo: self.session().state().tempo,
            rate: self.sample_rate(),
            start,
            span,
            scale: self.scale_factor,
        });
        let hidden = self.node_dialog_open();
        let playing = self.engine().is_playing();
        let mut tracks = column![];
        for (id, lanes) in &self.lanes {
            let Some(track) = self.session().state().track(*id) else {
                continue;
            };
            tracks = tracks.push(self.track_header(*id, &track.name));
            let band = selected
                .as_ref()
                .filter(|(ids, _)| ids.contains(id))
                .and_then(|(_, range)| band(range.start(), range.end(), start, span));
            // Behind a node dialog the lanes are hidden: space of the same height keeps the
            // pane's scrolling (ADR-0095).
            if hidden {
                tracks = tracks
                    .push(Space::new().height(Length::Fixed(LANE_HEIGHT * lanes.len() as f32)));
                continue;
            }
            for lane in lanes {
                let hover = self.note_hover.filter(|h| h.track == *id && !playing);
                let view = LaneView {
                    lane,
                    track: *id,
                    dragging,
                    generation: self.generation,
                    start,
                    span,
                    scale: self.scale_factor,
                    stopped: !playing,
                    hovering: hover.is_some(),
                };
                let tip = hover
                    .zip(track.notation.as_ref())
                    .map(|(h, notation)| NoteTip {
                        at: iced::Point::new(h.x, h.y),
                        label: note_label(h.pitch, notation),
                    });
                // The cursor is stacked above the lane, in a layer of its own, to draw over
                // the lane's image.
                tracks = tracks.push(
                    stack![
                        canvas(view).width(Fill).height(Fill),
                        canvas(CursorView {
                            at: cursor,
                            band,
                            grid,
                            notes: lane.midi.as_ref(),
                            tip,
                        })
                        .width(Fill)
                        .height(Fill),
                    ]
                    .width(Fill)
                    .height(Length::Fixed(LANE_HEIGHT)),
                );
            }
        }
        for lane in &self.session().state().curves {
            tracks = tracks.push(self.curve_header(lane.id, &lane.name));
            if hidden {
                tracks = tracks.push(Space::new().height(Length::Fixed(LANE_HEIGHT)));
                continue;
            }
            // While dragging, the live shape is drawn, not yet recorded.
            let points = match &self.curve_drag {
                Some(drag) if drag.curve == lane.id => drag.live.as_slice(),
                _ => lane.curve.points(),
            };
            let selected = self
                .curve_point()
                .filter(|(curve, _)| *curve == lane.id)
                .map(|(_, i)| i);
            let view = CurveLaneView {
                curve: lane.id,
                points,
                start,
                span,
                selected,
                dragging: self.curve_drag.as_ref().is_some_and(|d| d.curve == lane.id),
            };
            tracks = tracks.push(
                stack![
                    canvas(view).width(Fill).height(Fill),
                    canvas(CursorView {
                        at: cursor,
                        band: None,
                        grid,
                        notes: None,
                        tip: None,
                    })
                    .width(Fill)
                    .height(Fill),
                ]
                .width(Fill)
                .height(Length::Fixed(LANE_HEIGHT)),
            );
        }
        let add = container(
            button(text("+").size(24).center())
                .on_press(Message::OpenMenu(Menu::AddTrack))
                .width(Length::Fixed(44.0))
                .height(Length::Fixed(44.0))
                .style(theme::tool(false, Place::Alone)),
        )
        .padding(16);
        column![tracks, add].width(Fill).into()
    }

    /// The name of `what`, or the rename field while it is being renamed.
    fn header_label<'a>(&'a self, what: Renaming, name: &'a str) -> Element<'a, Message> {
        let placeholder = match what {
            Renaming::Track(_) => "Track name",
            Renaming::Curve(_) => "Curve name",
        };
        match &self.renaming {
            Some((renaming, typed)) if *renaming == what => text_input(placeholder, typed)
                .id(RENAME_INPUT)
                .on_input(Message::RenameText)
                .on_submit(Message::FinishRename)
                .size(14)
                .padding([1, 4])
                .width(Length::Fixed(260.0))
                .into(),
            _ => text(name.to_owned()).size(15).into(),
        }
    }

    /// A curve lane's header: its name, or the rename field, and its ≡ menu.
    fn curve_header<'a>(&'a self, id: CurveId, name: &'a str) -> Element<'a, Message> {
        container(
            row![
                self.header_label(Renaming::Curve(id), name),
                Space::new().width(Fill),
                burger(Menu::Curve(id), 14.0, 4.0)
            ]
            .align_y(Alignment::Center),
        )
        .padding([0, 6])
        .width(Fill)
        .center_y(Length::Fixed(HEADER_HEIGHT))
        .style(theme::chrome)
        .into()
    }

    fn track_header<'a>(&'a self, id: TrackId, name: &'a str) -> Element<'a, Message> {
        let state = self.session().state();
        let instrument = state
            .track(id)
            .is_some_and(|t| t.kind == TrackKind::Midi)
            .then(|| match crate::midi_edit::instrument_of(state, id) {
                Some(kind) => crate::midi_edit::instrument_name(kind).to_owned(),
                None => "No instrument".to_owned(),
            });
        let mut label = row![self.header_label(Renaming::Track(id), name)]
            .spacing(8)
            .align_y(Alignment::Center);
        if let Some(instrument) = instrument {
            label = label.push(text(instrument).size(12));
        }
        let playing = self.engine().is_playing();
        let unless_playing = |message: Message| (!playing).then_some(message);
        let arming = self.arming(id);
        let mut controls = row![chip(
            "Arm",
            unless_playing(Message::Arm(id)),
            self.is_armed(id),
            Accent::Record
        )]
        .spacing(4)
        .align_y(Alignment::Center);
        if let Some((monitor, input)) = arming {
            controls = controls.push(chip(
                "Monitor",
                unless_playing(Message::Monitor(id)),
                monitor,
                Accent::Audio,
            ));
            let choices = self.input_choices(id);
            let selected = choices.contains(&input).then_some(input);
            controls = controls.push(
                pick_list(choices, selected, move |choice| Message::Input(id, choice))
                    .placeholder("No input")
                    .text_size(12)
                    .padding([1, 6]),
            );
            controls = controls.push(input_meter(self.input_levels(id)));
        }
        if let Some((monitor, input)) = self.midi_arming(id) {
            controls = controls.push(chip(
                "Monitor",
                unless_playing(Message::Monitor(id)),
                monitor,
                Accent::Audio,
            ));
            let choices = self.midi_input_choices().to_vec();
            let selected = choices
                .iter()
                .find(|c| Some(c.id.as_str()) == input)
                .cloned();
            controls = controls.push(
                pick_list(choices, selected, move |choice| {
                    Message::MidiInput(id, choice)
                })
                .placeholder("No MIDI input")
                .text_size(12)
                .padding([1, 6]),
            );
            controls = controls.push(midi_activity(self.midi_active(id)));
        }
        container(
            row![
                label,
                Space::new().width(Fill),
                controls,
                gap(6.0),
                burger(Menu::Track(id), 14.0, 4.0)
            ]
            .align_y(Alignment::Center),
        )
        .padding([0, 6])
        .width(Fill)
        .center_y(Length::Fixed(HEADER_HEIGHT))
        .style(theme::chrome)
        .into()
    }

    /// Where `menu` opens, in the window, for a window of `size`.
    fn menu_position(&self, menu: Menu, size: Size) -> (f32, f32) {
        let track_pane = self.track_pane_width(size.width);
        let pane_top = BAR_HEIGHT + SPACING - self.scrolled;
        let (x, y) = match menu {
            Menu::App => (size.width - MENU_WIDTH - 8.0, BAR_HEIGHT),
            Menu::Track(_) | Menu::Curve(_) => {
                let header = self
                    .pane_rows()
                    .0
                    .into_iter()
                    .find_map(|row| match (row, menu) {
                        (PaneRow::Track { id, header, .. }, Menu::Track(t)) if id == t => {
                            Some(header)
                        }
                        (PaneRow::Curve { id, header, .. }, Menu::Curve(c)) if id == c => {
                            Some(header)
                        }
                        _ => None,
                    })
                    .unwrap_or(0.0);
                (
                    track_pane - MENU_WIDTH - 8.0,
                    pane_top + header + HEADER_HEIGHT,
                )
            }
            Menu::AddTrack => (16.0, pane_top + self.tracks_height() + 16.0 + 46.0),
            Menu::AddNode => (
                size.width - MENU_WIDTH - 24.0,
                BAR_HEIGHT + SPACING + 12.0 + ADD_BUTTON + 4.0,
            ),
            Menu::Click => (
                CLICK_DIALOG_X,
                size.height - BAR_HEIGHT - CLICK_DIALOG_HEIGHT,
            ),
            Menu::Quantize => (QUANTIZE_DIALOG_X, BAR_HEIGHT),
            Menu::Key(id) => {
                let (_, y) = self.menu_position(Menu::Track(id), size);
                // Clamped to the window below, which allows for a menu's width only.
                let x = (track_pane - KEY_DIALOG_WIDTH - 8.0)
                    .clamp(0.0, (size.width - KEY_DIALOG_WIDTH).max(0.0));
                return (x, y);
            }
            Menu::Device => {
                let items = self.devices.0.len().max(1) as f32;
                (
                    12.0,
                    size.height - BAR_HEIGHT - items * MENU_ITEM_HEIGHT - 12.0,
                )
            }
        };
        (
            x.clamp(0.0, (size.width - MENU_WIDTH).max(0.0)),
            y.clamp(0.0, (size.height - 120.0).max(0.0)),
        )
    }

    /// The height of every track's and curve's header and lanes.
    fn tracks_height(&self) -> f32 {
        self.pane_rows().1
    }

    fn menu_entries(&self, menu: Menu) -> Element<'_, Message> {
        let stopped = !self.engine().is_playing();
        let when_stopped = |message: Message| stopped.then_some(message);
        let entries = match menu {
            Menu::App => {
                let can_switch = self.can_switch_project();
                let when_idle = |message: Message| can_switch.then_some(message);
                vec![
                    Entry::item("New project…", when_idle(Message::NewProject)),
                    Entry::item("Open…", when_idle(Message::OpenProject)),
                    Entry::Separator,
                    Entry::item("Import…", when_stopped(Message::Import)),
                    Entry::item("Export…", Some(Message::Export)),
                    Entry::item("Share/Archive…", when_stopped(Message::Archive)),
                    Entry::Separator,
                    Entry::item("Quit", Some(Message::Quit)),
                ]
            }
            Menu::Track(id) => {
                let midi = self
                    .session()
                    .state()
                    .track(id)
                    .is_some_and(|t| t.kind == TrackKind::Midi);
                let mut entries = vec![
                    Entry::item("Rename", Some(Message::StartRename(Renaming::Track(id)))),
                    Entry::item(
                        "Import audio into…",
                        (!midi)
                            .then(|| when_stopped(Message::ImportInto(id)))
                            .flatten(),
                    ),
                    Entry::item("Delete", when_stopped(Message::DeleteTrack(id))),
                ];
                if midi {
                    entries.push(Entry::Separator);
                    entries.push(self.key_entry(id));
                    entries.extend(self.instrument_entries(id));
                    entries.extend(self.midi_out_entries(id));
                }
                entries
            }
            Menu::Curve(id) => vec![
                Entry::item("Rename", Some(Message::StartRename(Renaming::Curve(id)))),
                Entry::item("Delete", when_stopped(Message::DeleteCurve(id))),
            ],
            Menu::AddTrack => vec![
                Entry::item("Mono track", when_stopped(Message::AddTrack(Layout::Mono))),
                Entry::item(
                    "Stereo track",
                    when_stopped(Message::AddTrack(Layout::Stereo)),
                ),
                Entry::item("MIDI track", when_stopped(Message::AddMidiTrack)),
                Entry::item("Automation curve", when_stopped(Message::AddCurve)),
            ],
            Menu::Click => return self.click_dialog(),
            Menu::Quantize => return self.quantize_dialog(),
            Menu::Key(id) => return self.key_dialog(id),
            Menu::Device => self.device_menu(),
            Menu::AddNode => vec![
                Entry::item("Mixer", Some(Message::AddNode(NewNode::Mixer))),
                Entry::item("MIDI Out", Some(Message::AddNode(NewNode::MidiOut))),
                Entry::Separator,
            ]
            .into_iter()
            .chain(
                effect_entries()
                    .into_iter()
                    .map(|(name, node)| Entry::item(name, Some(Message::AddNode(node)))),
            )
            .chain(
                (!instruments::INSTRUMENTS.is_empty())
                    .then_some(Entry::Separator)
                    .into_iter()
                    .chain(instruments::INSTRUMENTS.iter().map(|instrument| {
                        Entry::item(
                            instrument.name,
                            Some(Message::AddNode(NewNode::Instrument(instrument.id))),
                        )
                    })),
            )
            .collect(),
        };
        dropdown(entries)
    }
}

/// The "+" menu's effects group: each built-in effect and the feedback delay, by name ignoring
/// case (ADR-0163).
fn effect_entries() -> Vec<(&'static str, NewNode)> {
    let mut entries: Vec<(&'static str, NewNode)> = audio_effects::EFFECTS
        .iter()
        .map(|effect| (effect.name, NewNode::Effect(effect.id)))
        .chain(std::iter::once(("Feedback", NewNode::FeedbackDelay)))
        .collect();
    entries.sort_by_key(|(name, _)| name.to_lowercase());
    entries
}

/// The part of frames `from..to` in the view of `span` frames from `start`, as fractions of the
/// lane's width; `None` if none of it is visible.
fn band(from: u64, to: u64, start: u64, span: u64) -> Option<(f32, f32)> {
    let end = start.saturating_add(span);
    if to <= start || from >= end || span == 0 {
        return None;
    }
    let fraction = |frame: u64| (frame.clamp(start, end) - start) as f32 / span as f32;
    Some((fraction(from), fraction(to)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_effect_entries_sorted_with_feedback() {
        let entries = effect_entries();
        let names: Vec<String> = entries
            .iter()
            .map(|(name, _)| name.to_lowercase())
            .collect();
        assert!(names.windows(2).all(|pair| pair[0] <= pair[1]));
        assert!(entries.contains(&("Feedback", NewNode::FeedbackDelay)));
        assert_eq!(entries.len(), audio_effects::EFFECTS.len() + 1);
    }

    #[test]
    fn test_band_clips_to_the_view() {
        assert_eq!(band(100, 300, 0, 1_000), Some((0.1, 0.3)));
        assert_eq!(band(0, 2_000, 500, 1_000), Some((0.0, 1.0)));
        assert_eq!(band(0, 500, 500, 1_000), None);
        assert_eq!(band(1_500, 1_600, 500, 1_000), None);
    }
}
