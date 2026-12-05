//! Names for imported and recorded files in the bundle's `audio/` directory (ADR-0053,
//! ADR-0078).

use std::collections::HashSet;
use std::path::Path;

/// The longest stem kept from the imported file's name, in characters.
const MAX_STEM: usize = 64;

/// The imported file's name reduced to a safe stem, as [`safe_stem`] does.
pub(crate) fn stem(path: &Path) -> String {
    let raw = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    safe_stem(&raw)
}

/// `raw`, such as a track's name, reduced to a safe file-name stem: letters, digits, spaces, `-`
/// and `_` kept, anything else replaced by `_`, at most 64 characters, `audio` if nothing useful
/// is left.
pub fn safe_stem(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == ' ' || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(MAX_STEM)
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.chars().all(|c| c == '_') {
        "audio".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// What file names that some file system takes for the same name have in common: names that differ
/// only by case have one key, as do a few more, such as those with `ß` and `ss`. New names are
/// chosen to differ in it from every other, so a project can be copied to any system.
pub fn name_key(name: &str) -> String {
    name.to_uppercase().to_lowercase()
}

/// File names for `channels` channels of an import or recording from `stem`:
/// `<stem> <n>.wav` for mono, `<stem> <n> L.wav` and `<stem> <n> R.wav` for stereo, with the
/// smallest `n` from 1 that is free for every channel: no file in `dir` has such a name, or one
/// that differs only by case.
pub fn unique_names(dir: &Path, stem: &str, channels: usize) -> Vec<String> {
    let taken: HashSet<String> = std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .filter_map(|e| Some(name_key(&e.ok()?.file_name().to_string_lossy())))
                .collect()
        })
        .unwrap_or_default();
    // The file system has its own idea of which names are the same, so it is asked as well.
    free_names(stem, channels, |name| {
        taken.contains(&name_key(name)) || dir.join(name).exists()
    })
}

/// The names [`unique_names`] gives where `is_taken` says which are in use.
fn free_names(stem: &str, channels: usize, is_taken: impl Fn(&str) -> bool) -> Vec<String> {
    let suffixes: &[&str] = if channels == 2 { &[" L", " R"] } else { &[""] };
    (1u64..)
        .map(|n| {
            suffixes
                .iter()
                .map(|s| format!("{stem} {n}{s}.wav"))
                .collect::<Vec<_>>()
        })
        .find(|names| !names.iter().any(|name| is_taken(name)))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_stem_keeps_safe_characters_only() {
        assert_eq!(
            stem(Path::new("/x/Lead Vox_take-2.flac")),
            "Lead Vox_take-2"
        );
        assert_eq!(stem(Path::new("a/../b:c.wav")), "b_c");
        assert_eq!(stem(Path::new("..wav")), "audio");
        assert_eq!(stem(Path::new("Grüße.mp3")), "Grüße");
        assert_eq!(stem(Path::new(&"x".repeat(300))).len(), MAX_STEM);
    }

    #[test]
    fn test_unique_names_skips_names_differing_only_by_case()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("debussy-naming-{}", std::process::id()));
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
        std::fs::create_dir_all(&dir)?;
        assert_eq!(unique_names(&dir, "vox", 1), ["vox 1.wav"]);
        std::fs::write(dir.join("Vox 1.wav"), b"")?;
        std::fs::write(dir.join("VOX 2 R.wav"), b"")?;
        assert_eq!(unique_names(&dir, "vox", 1), ["vox 2.wav"]);
        assert_eq!(unique_names(&dir, "vox", 2), ["vox 1 L.wav", "vox 1 R.wav"]);
        std::fs::write(dir.join("Vox 1 l.wav"), b"")?;
        assert_eq!(unique_names(&dir, "vox", 2), ["vox 3 L.wav", "vox 3 R.wav"]);
        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn test_name_key_joins_names_some_file_system_joins() {
        for (a, b) in [("Vox", "vOX"), ("Weiß", "WEISS"), ("ς", "σ"), ("É", "é")] {
            assert_eq!(name_key(a), name_key(b), "{a} {b}");
        }
        assert_ne!(name_key("Vox 1"), name_key("Vox 2"));
    }
}
