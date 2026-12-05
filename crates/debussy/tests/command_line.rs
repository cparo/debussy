//! The real program run from the command line: what it writes, where, and its exit code
//! (`docs/architecture/startup.md` "Printed messages and startup errors"). On Windows a release
//! build has no console of its own, so these matter most when run with `--release`.

mod support;

use std::error::Error;
use std::fs;
use std::io::Read;
use std::process::Stdio;

use support::{debussy, run, scratch, wait, write_tone};

#[test]
fn test_import_and_export_print_the_result_and_end_with_0() -> Result<(), Box<dyn Error>> {
    let dir = scratch("export")?;
    let (project, tone, mix) = (
        dir.join("Grüße.debussy"),
        dir.join("tone.wav"),
        dir.join("mix.wav"),
    );
    write_tone(&tone)?;
    let mut command = debussy();
    command.arg(&project).arg("--import").arg(&tone);
    command.arg("--export").arg(&mix);
    let (code, out, err) = run(&mut command, &dir)?;
    assert_eq!((code, err.as_str()), (0, ""));
    assert_eq!(out, format!("exported {}\n", mix.display()));
    let mix = fs::read(&mix)?;
    // Half a second of 24-bit stereo, and not silent.
    assert!(mix.len() > 24_000 * 6, "{}", mix.len());
    assert!(mix[100..].iter().any(|&b| b != 0));

    // Through a pipe, as `debussy … | more` is.
    let mut child = debussy()
        .arg(&project)
        .arg("--export")
        .arg(dir.join("again.wav"))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let code = wait(&mut child)?.code();
    let mut out = String::new();
    child
        .stdout
        .take()
        .ok_or("no pipe")?
        .read_to_string(&mut out)?;
    assert_eq!(code, Some(0));
    assert!(out.starts_with("exported "), "{out:?}");
    Ok(())
}

#[test]
fn test_wrong_arguments_and_failures_end_with_1_and_say_why() -> Result<(), Box<dyn Error>> {
    let dir = scratch("wrong")?;
    let project = dir.join("Song.debussy");
    for (args, says) in [
        (&["--bogus"][..], "unknown option --bogus"),
        (&["--export", "mix.wav"], "need a project"),
        (
            &["Song.debussy", "--import", "missing.wav"],
            "importing missing.wav",
        ),
        (
            &["Song.debussy", "--export", "mix.xyz"],
            "cannot export to .xyz",
        ),
    ] {
        let mut command = debussy();
        command.current_dir(&dir).args(args);
        let (code, out, err) = run(&mut command, &dir)?;
        assert_eq!((code, out.as_str()), (1, ""), "{args:?}");
        assert!(err.contains(says), "{args:?}: {err}");
    }
    assert!(project.is_dir());
    Ok(())
}

#[test]
fn test_what_is_no_project_is_refused_and_left_as_it_is() -> Result<(), Box<dyn Error>> {
    let dir = scratch("no-project")?;
    let archive = dir.join("Song.debussy.zip");
    fs::write(&archive, b"PK, or so it says")?;
    let folder = dir.join("Samples");
    fs::create_dir(&folder)?;
    fs::write(folder.join("kick.tmp"), b"kept")?;
    let project = dir.join("Song.debussy");
    let mix = dir.join("mix.wav");
    let export = |path: &std::path::Path| {
        let mut command = debussy();
        command.arg(path).arg("--export").arg(&mix);
        run(&mut command, &dir)
    };
    assert_eq!(export(&project)?.0, 0);

    for (path, says) in [
        (archive.clone(), "named like a project archive"),
        (
            dir.join("Missing.debussy.ZIP"),
            "named like a project archive",
        ),
        (folder.clone(), "is not a Debussy project"),
        (
            archive.with_file_name("mix.wav"),
            "is not a Debussy project",
        ),
        (project.join("New.debussy"), "is inside a project"),
    ] {
        let (code, _, err) = export(&path)?;
        assert_eq!(code, 1, "{}", path.display());
        assert!(err.contains(says), "{err}");
        assert!(!err.contains(r"\\?\"), "{err}");
    }
    assert_eq!(fs::read(&archive)?, b"PK, or so it says");
    assert!(!dir.join("Missing.debussy.ZIP").exists());
    assert!(!project.join("New.debussy").exists());
    assert_eq!(fs::read_dir(&folder)?.count(), 1);
    Ok(())
}

/// Started from Command Prompt or PowerShell without redirection, the program writes to their
/// window. `console.ps1` runs it there and reads the window's text back.
#[cfg(windows)]
#[test]
fn test_output_shows_in_the_console_it_was_started_from() -> Result<(), Box<dyn Error>> {
    use std::process::Command;

    let dir = scratch("console")?;
    let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/console.ps1");
    // A new window of its own, so that nothing of this test's is inherited.
    let mut command = Command::new("powershell");
    command
        .args(["-NoProfile", "-NonInteractive", "-Command"])
        .arg(
            "Start-Process powershell -Wait -WindowStyle Minimized -ArgumentList \
             '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', \
             ('\"' + $env:DEBUSSY_SCRIPT + '\"')",
        )
        .env("DEBUSSY_SCRIPT", &script)
        .env("DEBUSSY_EXE", env!("CARGO_BIN_EXE_debussy"))
        .env("DEBUSSY_DIR", &dir);
    let (code, _, err) = run(&mut command, &dir)?;
    assert_eq!(code, 0, "{err}");
    let text = fs::read_to_string(dir.join("screen.txt"))?;
    println!("{text}");
    for says in [
        "from a batch file: exported batch.wav",
        "a batch file sees 0",
        "from PowerShell: exported powershell.wav",
        "PowerShell sees 0",
        "unknown option --bogus",
        "PowerShell sees 1",
    ] {
        assert!(text.contains(says), "{says:?} is not on the screen");
    }
    // `>` in a batch file sends the output to the file, and only there.
    assert_eq!(
        fs::read_to_string(dir.join("redirected.txt"))?,
        "exported redirected.wav\n"
    );
    assert!(!text.contains("exported redirected.wav"));
    Ok(())
}
