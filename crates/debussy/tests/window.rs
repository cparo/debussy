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

/// What `window.ps1` says about the window of process `pid`, as `name=value` lines, after closing
/// it. The picture goes to `<picture>.png` in `dir`.
fn look_and_close(pid: u32, dir: &Path, picture: &str) -> Result<String, Box<dyn Error>> {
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
        .env("DEBUSSY_PID", pid.to_string())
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
    let seen = look_and_close(child.id(), dir, picture);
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
    let start = |arguments: &str| -> Result<String, Box<dyn Error>> {
        let mut command = Command::new("powershell");
        // `Start-Process` starts it as the file manager does. It is ended after a minute.
        command
            .args(["-NoProfile", "-NonInteractive", "-Command"])
            .arg(
                "$p = Start-Process $env:DEBUSSY_EXE $env:DEBUSSY_ARGS -PassThru; \
                 $null = $p.Handle; $p.Id | Set-Content -Encoding ascii $env:DEBUSSY_ID; \
                 if (-not $p.WaitForExit(60000)) { $p.Kill(); 'killed' } else { $p.ExitCode }",
            )
            .env("DEBUSSY_EXE", env!("CARGO_BIN_EXE_debussy"))
            .env("DEBUSSY_ARGS", arguments)
            .env("DEBUSSY_ID", dir.join("id.txt"))
            .current_dir(&dir);
        let out = dir.join("starter");
        fs::create_dir_all(&out)?;
        Ok(run(&mut command, &out)?.1.trim().to_owned())
    };

    let folder = dir.join("Samples");
    fs::create_dir(&folder)?;
    let ended = std::thread::scope(|scope| -> Result<String, Box<dyn Error>> {
        let started = scope.spawn(|| start("Samples").map_err(|e| e.to_string()));
        let id = dir.join("id.txt");
        let pid = loop {
            let text = fs::read_to_string(&id).unwrap_or_default();
            if let Ok(pid) = text.trim().parse() {
                break pid;
            }
            if started.is_finished() {
                return Err("it did not start".into());
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        };
        let seen = look_and_close(pid, &dir, "message")?;
        assert!(seen.contains("title=Debussy"), "{seen}");
        // The class of every message box.
        assert!(seen.contains("class=#32770"), "{seen}");
        Ok(started.join().map_err(|_| "it panicked")??)
    })?;
    assert_eq!(ended, "1");

    // What a script may run ends by itself, though nobody sees why.
    assert_eq!(start("Samples --export mix.wav")?, "1");
    assert_eq!(start("--bogus")?, "1");
    Ok(())
}
