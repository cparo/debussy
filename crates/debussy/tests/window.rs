//! The real program's window on Windows: it opens, draws and closes. These open windows on the
//! desktop, so they run only when asked for, as CI does:
//! `cargo test -p debussy --test window -- --ignored --test-threads 1`.

#![cfg(windows)]

mod support;

use std::error::Error;
use std::fs;
use std::path::Path;
use std::process::Command;

use support::{debussy, run, scratch, wait, write_tone};

/// What `window.ps1` says about the window of process `pid`, or of any `debussy`, as `name=value`
/// lines, after closing it. The picture goes to `<picture>.png` in `dir`.
fn look_and_close(pid: Option<u32>, dir: &Path, picture: &str) -> Result<String, Box<dyn Error>> {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/window.ps1");
    let seen = dir.join("seen.txt");
    let mut command = Command::new("powershell");
    command
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
        ])
        .arg("-File")
        .arg(script)
        .env(
            "DEBUSSY_PID",
            pid.map_or_else(String::new, |p| p.to_string()),
        )
        .env("DEBUSSY_DIR", dir)
        .env("DEBUSSY_PICTURE", picture);
    let (code, _, err) = run(&mut command, dir)?;
    if code != 0 {
        return Err(err.into());
    }
    let seen = fs::read_to_string(seen)?;
    println!("{picture}: {}", seen.replace("\r\n", " "));
    Ok(seen)
}

/// The number after `name=` in `seen`.
fn number(seen: &str, name: &str) -> Result<usize, Box<dyn Error>> {
    let value = seen
        .lines()
        .find_map(|line| line.strip_prefix(name)?.strip_prefix('='))
        .ok_or("not seen")?;
    Ok(value.parse()?)
}

/// Opens the window with `args` and the renderer `backend`, and checks that it draws, and that
/// closing it ends the program well.
fn open_and_close(
    dir: &Path,
    args: &[&Path],
    backend: &str,
    picture: &str,
) -> Result<(), Box<dyn Error>> {
    let log = dir.join(format!("{picture}.txt"));
    let mut child = debussy()
        .args(args)
        .env("ICED_BACKEND", backend)
        .stdout(fs::File::create(&log)?)
        .stderr(fs::File::options().append(true).open(&log)?)
        .spawn()?;
    let seen = look_and_close(Some(child.id()), dir, picture);
    if seen.is_err() {
        let _ = child.kill();
    }
    let status = wait(&mut child)?;
    let log = fs::read_to_string(&log)?;
    let seen = seen.map_err(|e| format!("{e}\n{log}"))?;
    assert!(status.success(), "{status}: {log}");
    assert_eq!(log, "");
    assert!(seen.contains("title=Debussy"), "{seen}");
    assert!(seen.contains("responding=True"), "{seen}");
    // The script shares the test's console, which a release build has left again.
    assert!(
        cfg!(debug_assertions) || seen.contains("console=False"),
        "{seen}"
    );
    // Text alone has many, from its smooth edges; a window that drew nothing has one or two.
    assert!(number(&seen, "colours")? > 20, "{seen}");
    Ok(())
}

#[test]
#[ignore = "opens windows on the desktop"]
fn test_window_opens_draws_and_closes() -> Result<(), Box<dyn Error>> {
    let dir = scratch("window")?;
    let (project, tone) = (dir.join("Song.debussy"), dir.join("tone.wav"));
    write_tone(&tone)?;
    let mut command = debussy();
    command.arg(&project).arg("--import").arg(&tone);
    command.arg("--export").arg(dir.join("mix.wav"));
    assert_eq!(run(&mut command, &dir)?.0, 0);

    open_and_close(&dir, &[], "tiny-skia", "start-software")?;
    open_and_close(&dir, &[&project], "tiny-skia", "project-software")?;
    // Through whatever graphics adapter there is, which may be Windows' own software one.
    open_and_close(&dir, &[&project], "wgpu", "project-gpu")?;
    Ok(())
}

/// Started as the file manager does, without a console or any output, a release build shows why it
/// cannot start. A debug build has its own console for that.
#[cfg(not(debug_assertions))]
#[test]
#[ignore = "opens windows on the desktop"]
fn test_startup_error_without_a_console_shows_in_a_message() -> Result<(), Box<dyn Error>> {
    let dir = scratch("message")?;
    // The script host has no console, as the file manager has none.
    let script = dir.join("start.js");
    fs::write(
        &script,
        "var shell = new ActiveXObject('WScript.Shell');\n\
         var exe = shell.Environment('Process')('DEBUSSY_EXE');\n\
         var args = shell.Environment('Process')('DEBUSSY_ARGS');\n\
         WScript.Quit(shell.Run('\"' + exe + '\" ' + args, 1, true));\n",
    )?;
    let start = |arguments: &str| {
        Command::new("wscript")
            .args(["//B", "//Nologo"])
            .arg(&script)
            .env("DEBUSSY_EXE", env!("CARGO_BIN_EXE_debussy"))
            .env("DEBUSSY_ARGS", arguments)
            .current_dir(&dir)
            .spawn()
    };

    fs::create_dir(dir.join("Samples"))?;
    let mut started = start("Samples")?;
    let seen = look_and_close(None, &dir, "message");
    let status = wait(&mut started)?;
    let seen = seen?;
    // The class of every message box.
    assert!(seen.contains("class=#32770"), "{seen}");
    assert_eq!(status.code(), Some(1));

    // What a script may run ends by itself, though nobody sees why.
    for arguments in ["Samples --export mix.wav", "--bogus"] {
        assert_eq!(wait(&mut start(arguments)?)?.code(), Some(1), "{arguments}");
    }
    Ok(())
}
