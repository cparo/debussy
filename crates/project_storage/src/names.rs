//! File names that work on every system (`docs/architecture/project.md` "File names", ADR-0194):
//! one rule on all of them, so a project made on one opens on another.

use std::collections::BTreeMap;

/// The longest audio file name, in bytes.
pub const MAX_FILE_NAME_BYTES: usize = 255;

/// Names Windows keeps for devices, whatever their case and extension.
const DEVICE_NAMES: [&str; 6] = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"];

/// Device names Windows keeps with a digit after them.
const NUMBERED_DEVICE_NAMES: [&str; 2] = ["COM", "LPT"];

/// Whether `name` is a plain file name inside `audio/`: no directory parts, no `..`, not hidden,
/// not empty, at most [`MAX_FILE_NAME_BYTES`], and a name Windows accepts and keeps as it is.
pub(crate) fn is_plain_file_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_FILE_NAME_BYTES
        && !name.starts_with('.')
        && !name.contains(['/', '\\', ':'])
        && !name.contains(is_forbidden_in_windows)
        && !name.ends_with(['.', ' '])
        && !is_device_name(name)
}

/// `name` with what Windows would refuse in it changed: forbidden characters become `_`, and a
/// device name has one put before it. `name` has no directory parts.
pub(crate) fn cleaned(name: &str) -> String {
    let name = name.replace(is_forbidden_in_windows, "_");
    if is_device_name(&name) {
        format!("_{name}")
    } else {
        name
    }
}

/// A character, other than those that make up a path, that Windows forbids in a file name, or a
/// control character.
fn is_forbidden_in_windows(c: char) -> bool {
    c.is_control() || matches!(c, '<' | '>' | '"' | '|' | '?' | '*')
}

/// Whether Windows takes `name` for a device: what comes before its first dot, less any spaces at
/// the end, is a device's name.
fn is_device_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end_matches(' ');
    DEVICE_NAMES.iter().any(|d| stem.eq_ignore_ascii_case(d))
        || NUMBERED_DEVICE_NAMES.iter().any(|device| {
            stem.get(..device.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(device))
                && matches!(
                    &stem[device.len()..],
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
        })
}

/// What names that differ only by case have in common. Two names with different keys may still be
/// one to some file system, so code that must not mix files up asks the file system too.
pub(crate) fn case_key(name: &str) -> String {
    name.to_lowercase()
}

/// Pairs of different names in `names` that differ only by case: each name of such a group with
/// the next.
pub(crate) fn case_clashes<'a>(
    names: impl IntoIterator<Item = &'a str>,
) -> Vec<(&'a str, &'a str)> {
    let mut seen: BTreeMap<String, &str> = BTreeMap::new();
    names
        .into_iter()
        .filter_map(|name| {
            let before = seen.insert(case_key(name), name)?;
            (before != name).then_some((before, name))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_plain_file_name_accepts_ordinary_names() {
        for name in [
            "Vox 1.wav",
            "Grüße 2 L.wav",
            "take-1.midilog",
            "20261107T153012.345Z.json",
            "a.b.wav",
            // Near to device names.
            "CON 1.wav",
            "Console.wav",
            "COM.wav",
            "COM10.wav",
            "COMÉ.wav",
            "my nul.wav",
            "~$;=,'!&.wav",
        ] {
            assert!(is_plain_file_name(name), "{name:?}");
        }
    }

    #[test]
    fn test_is_plain_file_name_refuses_what_a_system_would_not_keep() {
        for name in [
            "",
            ".hidden.wav",
            "..",
            "a/b.wav",
            "a\\b.wav",
            "C:b.wav",
            "a.wav:stream",
            "a\0.wav",
            "a\n.wav",
            "a\u{7f}.wav",
            "a<.wav",
            "a>.wav",
            "a\".wav",
            "a|.wav",
            "a?.wav",
            "a*.wav",
            "a.wav.",
            "a.wav ",
            "CON",
            "con.wav",
            "Nul.tar.wav",
            "PRN .wav",
            "aux.wav",
            "COM1.wav",
            "lpt9.wav",
            "com¹.wav",
            "conin$.wav",
            "CONOUT$",
        ] {
            assert!(!is_plain_file_name(name), "{name:?}");
        }
        assert!(is_plain_file_name(&"x".repeat(MAX_FILE_NAME_BYTES)));
        assert!(!is_plain_file_name(&"x".repeat(MAX_FILE_NAME_BYTES + 1)));
    }

    #[test]
    fn test_cleaned_gives_a_plain_name_and_keeps_one() {
        for (name, clean) in [
            ("Song.debussy", "Song.debussy"),
            ("Song .debussy", "Song .debussy"),
            ("What? \"Live\" *.debussy", "What_ _Live_ _.debussy"),
            ("a\tb.debussy", "a_b.debussy"),
            ("CON.debussy", "_CON.debussy"),
            ("nul.v2.debussy", "_nul.v2.debussy"),
        ] {
            assert_eq!(cleaned(name), clean);
            assert!(is_plain_file_name(clean), "{clean:?}");
        }
    }

    #[test]
    fn test_case_clashes_finds_names_differing_only_by_case() {
        assert_eq!(
            case_clashes(["VOX.wav", "Vox.wav", "a.wav", "vox.wav"]),
            [("VOX.wav", "Vox.wav"), ("Vox.wav", "vox.wav")]
        );
        assert_eq!(case_clashes(["É.wav", "é.wav"]), [("É.wav", "é.wav")]);
        // The same name twice is one file.
        assert!(case_clashes(["a.wav", "a.wav", "b.wav"]).is_empty());
    }
}
