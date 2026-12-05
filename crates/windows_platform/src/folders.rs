//! Where the app keeps its files on Windows, and a volume's free space
//! (`docs/architecture/platform.md` "Folders"). Windows Runtime classes answer these questions,
//! since they are safe to call (ADR-0191, ADR-0192).

use std::path::{Path, PathBuf};

use windows::Foundation::IReference;
use windows::Storage::{StorageFolder, UserDataPaths};
use windows::core::{HSTRING, Interface, Result};

/// The folder in the Music and local app data folders that holds Debussy's files.
const APP_FOLDER: &str = "Debussy";

/// The name Windows gives the free space of the volume a folder is on.
const FREE_SPACE: &str = "System.FreeSpace";

/// Where to look for `lame`: nowhere, as MP3 export is not available on Windows yet (#242).
pub fn lame_candidates() -> Vec<PathBuf> {
    Vec::new()
}

/// The signed-in user's own folder, such as `C:\Users\Ann`; `None` if Windows does not say.
pub fn home_dir() -> Option<PathBuf> {
    known_folder(UserDataPaths::Profile)
}

/// The folder new projects go in and Open lists: `Debussy` in the user's Music folder, wherever
/// they have moved it to; `None` if Windows does not say where that is.
pub fn projects_dir() -> Option<PathBuf> {
    let music = known_folder(UserDataPaths::Music)?;
    Some(music.join(APP_FOLDER))
}

/// Where the app settings live: `%LOCALAPPDATA%\Debussy\settings.json`; `None` if Windows does
/// not say where that is.
pub fn settings_path() -> Option<PathBuf> {
    let data = known_folder(UserDataPaths::LocalAppData)?;
    Some(data.join(APP_FOLDER).join("settings.json"))
}

/// The free space, in bytes, this user may fill on the volume holding the folder `dir`; `None` if
/// it cannot be found. Unpacking a project archive is limited by it
/// (`docs/architecture/archives.md` "Project archives").
pub fn available_space(dir: &Path) -> Option<u64> {
    let dir = std::path::absolute(dir).ok()?;
    // On a thread of its own, as waiting for a Windows Runtime operation can deadlock on a
    // window's thread.
    std::thread::scope(|scope| scope.spawn(|| free_space(&dir)).join())
        .ok()?
        .ok()
}

/// One of the signed-in user's known folders; `None` if it has no absolute path.
fn known_folder(folder: impl Fn(&UserDataPaths) -> Result<HSTRING>) -> Option<PathBuf> {
    let paths = UserDataPaths::GetDefault().ok()?;
    let path = PathBuf::from(folder(&paths).ok()?.to_os_string());
    path.is_absolute().then_some(path)
}

/// [`FREE_SPACE`] of the folder at the absolute path `dir`.
fn free_space(dir: &Path) -> Result<u64> {
    let folder = StorageFolder::GetFolderFromPathAsync(&HSTRING::from(dir))?.join()?;
    let name = HSTRING::from(FREE_SPACE);
    let names = vec![name.clone()];
    let values = folder
        .Properties()?
        .RetrievePropertiesAsync(Some(&names.into()))?
        .join()?;
    values.Lookup(&name)?.cast::<IReference<u64>>()?.Value()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_projects_dir_is_debussy_in_music() {
        let dir = projects_dir();
        assert!(
            dir.as_deref()
                .is_some_and(|d| d.ends_with("Debussy") && d.parent().is_some_and(Path::is_dir)),
            "{dir:?}"
        );
    }

    #[test]
    fn test_home_dir_is_the_user_profile() {
        let profile = std::env::var_os("USERPROFILE").map(PathBuf::from);
        assert!(profile.is_some());
        assert_eq!(home_dir(), profile);
    }

    #[test]
    fn test_settings_path_is_under_local_app_data() {
        let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
        assert!(local.is_some());
        assert_eq!(
            settings_path(),
            local.map(|d| d.join("Debussy").join("settings.json"))
        );
    }

    #[test]
    fn test_available_space_matches_what_dotnet_reports()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir();
        let script = "[IO.DriveInfo]::new($env:DEBUSSY_TEST_DIR).AvailableFreeSpace";
        let output = std::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .env("DEBUSSY_TEST_DIR", &dir)
            .output()?;
        let expected: u64 = String::from_utf8(output.stdout)?.trim().parse()?;
        let space = available_space(&dir).ok_or("no free space found")?;
        // Other tests write files meanwhile.
        assert!(
            space.abs_diff(expected) < 4 << 30,
            "{space}, not {expected}"
        );
        Ok(())
    }

    #[test]
    fn test_available_space_of_a_missing_folder_is_none() {
        let missing = std::env::temp_dir().join("debussy-no-such-folder");
        assert_eq!(available_space(&missing), None);
    }
}
