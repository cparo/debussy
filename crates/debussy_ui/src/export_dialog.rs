//! The Export dialog: the format and its settings, chosen before the save dialog asks where
//! (`docs/architecture/user-interface.md` "Files and devices", ADR-0130).

use iced::widget::{Space, column, container, row, text};
use iced::{Alignment, Element, Length};

use crate::app::Message;
use crate::theme;
use crate::view::{self, Face, group, tool};

/// The MP3 bit rates offered, in kilobits per second, lowest first.
pub const MP3_BITRATES: [u32; 3] = [128, 256, 320];
/// The dialog's width, in logical pixels.
const WIDTH: f32 = 440.0;

/// An export format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportKind {
    /// WAV, written in-house.
    Wav,
    /// FLAC.
    Flac,
    /// AAC, in an `.m4a` file.
    Aac,
    /// MP3, offered only when the host has LAME (ADR-0129).
    Mp3,
}

impl ExportKind {
    /// The file extension, without the dot.
    pub fn extension(self) -> &'static str {
        match self {
            ExportKind::Wav => "wav",
            ExportKind::Flac => "flac",
            ExportKind::Aac => "m4a",
            ExportKind::Mp3 => "mp3",
        }
    }

    /// The name shown for it.
    pub fn label(self) -> &'static str {
        match self {
            ExportKind::Wav => "WAV",
            ExportKind::Flac => "FLAC",
            ExportKind::Aac => "AAC",
            ExportKind::Mp3 => "MP3",
        }
    }
}

/// A WAV or FLAC export's sample format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportDepth {
    /// 16-bit integer, dithered.
    Int16,
    /// 24-bit integer, dithered.
    Int24,
    /// 32-bit float; WAV only.
    Float32,
}

/// What to export: the format, every format's own setting, and the channels. Switching format
/// keeps the others' settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExportSettings {
    /// The format.
    pub format: ExportKind,
    /// WAV's sample format.
    pub wav_depth: ExportDepth,
    /// FLAC's sample format: 16- or 24-bit.
    pub flac_depth: ExportDepth,
    /// AAC's bit rate: one of [`ExportOffer::aac_kbps`].
    pub aac_kbps: u32,
    /// MP3's bit rate: one of [`MP3_BITRATES`].
    pub mp3_kbps: u32,
    /// Whether to export the mono mix, `(L + R) × 0.7071`.
    pub mono: bool,
}

impl Default for ExportSettings {
    /// 24-bit stereo WAV; 24-bit FLAC, 256 kbit/s AAC and 320 kbit/s MP3 when picked.
    fn default() -> Self {
        ExportSettings {
            format: ExportKind::Wav,
            wav_depth: ExportDepth::Int24,
            flac_depth: ExportDepth::Int24,
            aac_kbps: 256,
            mp3_kbps: 320,
            mono: false,
        }
    }
}

/// The formats that can be exported here, besides WAV, which always can.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ExportOffer {
    /// Whether FLAC is.
    pub flac: bool,
    /// The AAC bit rates offered, in kilobits per second, lowest first; none without AAC.
    pub aac_kbps: Vec<u32>,
    /// Whether MP3 is: the host has LAME (ADR-0129).
    pub mp3: bool,
    /// Why formats the system usually has are missing, in words for the user, if they are.
    pub note: Option<String>,
}

impl ExportOffer {
    /// Whether `kind` is offered.
    pub fn has(&self, kind: ExportKind) -> bool {
        match kind {
            ExportKind::Wav => true,
            ExportKind::Flac => self.flac,
            ExportKind::Aac => !self.aac_kbps.is_empty(),
            ExportKind::Mp3 => self.mp3,
        }
    }
}

impl ExportSettings {
    /// These settings with anything not in `offer` changed: another format to the default, a 32-bit
    /// float FLAC to the default, an AAC bit rate to the nearest offered (the higher of two), and
    /// an MP3 bit rate not on the list to the default.
    pub fn offered(self, offer: &ExportOffer) -> ExportSettings {
        let defaults = ExportSettings::default();
        let nearest_aac = offer
            .aac_kbps
            .iter()
            .copied()
            .min_by_key(|&k| (k.abs_diff(self.aac_kbps), std::cmp::Reverse(k)));
        ExportSettings {
            format: if offer.has(self.format) {
                self.format
            } else {
                defaults.format
            },
            flac_depth: if self.flac_depth == ExportDepth::Float32 {
                defaults.flac_depth
            } else {
                self.flac_depth
            },
            // Without AAC, the setting is kept for a system that has it.
            aac_kbps: nearest_aac.unwrap_or(self.aac_kbps),
            mp3_kbps: if MP3_BITRATES.contains(&self.mp3_kbps) {
                self.mp3_kbps
            } else {
                defaults.mp3_kbps
            },
            ..self
        }
    }
}

/// The open Export dialog.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ExportDialog {
    /// The settings being chosen.
    pub(crate) settings: ExportSettings,
    /// What is offered.
    offer: ExportOffer,
    /// The label of each AAC bit rate offered.
    aac_labels: Vec<String>,
}

/// What a key message did to the dialog.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Key {
    /// Not a key the dialog takes; handle the message as usual.
    Ignored,
    /// The dialog took it; nothing else happens.
    Taken,
    /// The dialog took it and pressed a button: handle this message instead.
    Press(Message),
}

impl ExportDialog {
    /// The dialog, opening on `settings`, with the formats in `offer`.
    pub(crate) fn new(settings: ExportSettings, offer: ExportOffer) -> ExportDialog {
        ExportDialog {
            settings: settings.offered(&offer),
            aac_labels: offer
                .aac_kbps
                .iter()
                .map(|kbps| format!("{kbps} kbit/s"))
                .collect(),
            offer,
        }
    }

    /// Takes the keyboard while the dialog is open: Enter presses Export…, Escape cancels, and
    /// the other focus keys do nothing.
    pub(crate) fn key(&self, message: &Message) -> Key {
        match message {
            Message::ClearRange => Key::Press(Message::CancelExport),
            Message::Dialog(crate::node_dialog::DialogMessage::FocusPress) => {
                Key::Press(Message::ConfirmExport)
            }
            Message::Dialog(m) if m.is_focus_key() => Key::Taken,
            _ => Key::Ignored,
        }
    }

    /// Changes the settings to `settings`, as far as they are offered.
    pub(crate) fn set(&mut self, settings: ExportSettings) {
        self.settings = settings.offered(&self.offer);
    }

    /// The dialog: a row each for the format, its setting and the channels, then Cancel and
    /// Export….
    pub(crate) fn view(&self) -> Element<'_, Message> {
        let s = self.settings;
        fn choose(
            label: &str,
            changed: ExportSettings,
            lit: bool,
        ) -> (Face<'_>, Option<Message>, bool) {
            (
                Face::Label(label),
                Some(Message::ExportSettings(changed)),
                lit,
            )
        }
        let kinds = [
            ExportKind::Wav,
            ExportKind::Flac,
            ExportKind::Aac,
            ExportKind::Mp3,
        ];
        let formats = kinds
            .into_iter()
            .filter(|&k| self.offer.has(k))
            .map(|k| choose(k.label(), ExportSettings { format: k, ..s }, s.format == k))
            .collect();
        let (setting, options): (&str, Vec<_>) = match s.format {
            ExportKind::Wav => (
                "Bit depth",
                [
                    (ExportDepth::Int16, "16-bit"),
                    (ExportDepth::Int24, "24-bit"),
                    (ExportDepth::Float32, "32-bit float"),
                ]
                .into_iter()
                .map(|(d, label)| {
                    choose(
                        label,
                        ExportSettings { wav_depth: d, ..s },
                        s.wav_depth == d,
                    )
                })
                .collect(),
            ),
            ExportKind::Flac => (
                "Bit depth",
                [
                    (ExportDepth::Int16, "16-bit"),
                    (ExportDepth::Int24, "24-bit"),
                ]
                .into_iter()
                .map(|(d, label)| {
                    choose(
                        label,
                        ExportSettings { flac_depth: d, ..s },
                        s.flac_depth == d,
                    )
                })
                .collect(),
            ),
            ExportKind::Aac => (
                "Bit rate",
                self.offer
                    .aac_kbps
                    .iter()
                    .zip(&self.aac_labels)
                    .map(|(&k, label)| {
                        choose(label, ExportSettings { aac_kbps: k, ..s }, s.aac_kbps == k)
                    })
                    .collect(),
            ),
            ExportKind::Mp3 => (
                "Bit rate",
                MP3_BITRATES
                    .into_iter()
                    .zip(["128 kbit/s", "256 kbit/s", "320 kbit/s"])
                    .map(|(k, label)| {
                        choose(label, ExportSettings { mp3_kbps: k, ..s }, s.mp3_kbps == k)
                    })
                    .collect(),
            ),
        };
        let channels = vec![
            choose("Stereo", ExportSettings { mono: false, ..s }, !s.mono),
            choose("Mono", ExportSettings { mono: true, ..s }, s.mono),
        ];
        let line = |label: &'static str, buttons| {
            row![
                text(label).size(view::TOOL_TEXT),
                Space::new().width(Length::Fill),
                group(buttons),
            ]
            .spacing(10)
            .align_y(Alignment::Center)
        };
        let buttons = row![
            Space::new().width(Length::Fill),
            tool(Face::Label("Cancel"), Some(Message::CancelExport), false),
            tool(Face::Label("Export…"), Some(Message::ConfirmExport), true),
        ]
        .spacing(6);
        let body = column![
            text("Export mix").size(18),
            line("Format", formats),
            line(setting, options),
            line("Channels", channels),
        ]
        .push(
            self.offer
                .note
                .as_ref()
                .map(|note| text(note).size(view::TOOL_TEXT)),
        )
        .push(buttons)
        .spacing(16);
        container(body)
            .padding(16)
            .width(Length::Fixed(WIDTH))
            .style(theme::popup)
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::node_dialog::DialogMessage;

    /// Everything, with the AAC bit rates `aac_kbps`.
    fn offer(aac_kbps: &[u32]) -> ExportOffer {
        ExportOffer {
            flac: true,
            aac_kbps: aac_kbps.to_vec(),
            mp3: true,
            note: None,
        }
    }

    #[test]
    fn test_offered_drops_what_is_not_offered() {
        let odd = ExportSettings {
            format: ExportKind::Mp3,
            flac_depth: ExportDepth::Float32,
            aac_kbps: 320,
            mp3_kbps: 192,
            ..ExportSettings::default()
        };
        let all = offer(&[128, 192, 256]);
        let without_mp3 = ExportOffer {
            mp3: false,
            ..all.clone()
        };
        assert_eq!(
            odd.offered(&without_mp3),
            ExportSettings {
                format: ExportKind::Wav,
                ..ExportSettings::default()
            }
        );
        assert_eq!(odd.offered(&all).format, ExportKind::Mp3);
        // With only WAV, the AAC setting is kept for a system that has AAC.
        let flac = ExportSettings {
            format: ExportKind::Flac,
            ..odd
        };
        let only_wav = flac.offered(&ExportOffer::default());
        assert_eq!((only_wav.format, only_wav.aac_kbps), (ExportKind::Wav, 320));
    }

    #[test]
    fn test_offered_takes_the_nearest_aac_bit_rate() {
        let with = |aac_kbps| ExportSettings {
            aac_kbps,
            ..ExportSettings::default()
        };
        let windows = offer(&[96, 128, 160, 192]);
        for (saved, offered) in [(256, 192), (192, 192), (160, 160), (64, 96), (112, 128)] {
            assert_eq!(with(saved).offered(&windows).aac_kbps, offered);
        }
        let mac = offer(&[128, 192, 256]);
        for (saved, offered) in [(256, 256), (160, 192), (96, 128)] {
            assert_eq!(with(saved).offered(&mac).aac_kbps, offered);
        }
    }

    #[test]
    fn test_new_labels_every_aac_bit_rate() {
        let dialog = ExportDialog::new(ExportSettings::default(), offer(&[96, 128, 160, 192]));
        assert_eq!(
            dialog.aac_labels,
            ["96 kbit/s", "128 kbit/s", "160 kbit/s", "192 kbit/s"]
        );
    }

    #[test]
    fn test_key_enter_exports_and_escape_cancels() {
        let dialog = ExportDialog::new(ExportSettings::default(), offer(&[256]));
        assert_eq!(
            dialog.key(&Message::Dialog(DialogMessage::FocusPress)),
            Key::Press(Message::ConfirmExport)
        );
        assert_eq!(
            dialog.key(&Message::ClearRange),
            Key::Press(Message::CancelExport)
        );
        assert_eq!(
            dialog.key(&Message::Dialog(DialogMessage::FocusNext)),
            Key::Taken
        );
        assert_eq!(dialog.key(&Message::Tick), Key::Ignored);
    }

    #[test]
    fn test_set_keeps_each_formats_setting() {
        let mut dialog = ExportDialog::new(
            ExportSettings::default(),
            ExportOffer {
                mp3: false,
                ..offer(&[256])
            },
        );
        dialog.set(ExportSettings {
            format: ExportKind::Flac,
            flac_depth: ExportDepth::Int16,
            ..dialog.settings
        });
        dialog.set(ExportSettings {
            format: ExportKind::Mp3,
            ..dialog.settings
        });
        // MP3 is not offered, so the format goes back to the default; FLAC keeps its depth.
        assert_eq!(dialog.settings.format, ExportKind::Wav);
        assert_eq!(dialog.settings.flac_depth, ExportDepth::Int16);
    }
}
