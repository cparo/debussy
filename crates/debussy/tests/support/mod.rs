//! Running the real `debussy`, always with a time limit: a program that wrongly shows a message or
//! a window would otherwise wait for ever.

use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

/// The longest one run may take.
pub const LIMIT: Duration = Duration::from_secs(120);

/// A fresh, empty directory for one test.
pub fn scratch(name: &str) -> Result<PathBuf, Box<dyn Error>> {
    let dir = std::env::temp_dir().join(format!("debussy-run-{}-{name}", std::process::id()));
    if dir.exists() {
        fs::remove_dir_all(&dir)?;
    }
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// The program under test, with no input.
pub fn debussy() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_debussy"));
    command.stdin(Stdio::null());
    command
}

/// Waits for `child` to end, ending it if it takes longer than [`LIMIT`].
pub fn wait(child: &mut Child) -> Result<ExitStatus, Box<dyn Error>> {
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        if start.elapsed() > LIMIT {
            child.kill()?;
            child.wait()?;
            return Err("the program did not end by itself".into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Runs `command` in `dir`, and gives its exit code and what it wrote to standard output and
/// standard error, each sent to a file.
pub fn run(command: &mut Command, dir: &Path) -> Result<(i32, String, String), Box<dyn Error>> {
    let (out, err) = (dir.join("stdout.txt"), dir.join("stderr.txt"));
    let mut child = command
        .stdout(fs::File::create(&out)?)
        .stderr(fs::File::create(&err)?)
        .spawn()?;
    let status = wait(&mut child)?;
    Ok((
        status.code().ok_or("no exit code")?,
        fs::read_to_string(&out)?,
        fs::read_to_string(&err)?,
    ))
}

/// Writes half a second of a 440 Hz sine at `path`, as a mono 16-bit WAV file at 48 kHz.
pub fn write_tone(path: &Path) -> Result<(), Box<dyn Error>> {
    const RATE: u32 = 48_000;
    let data: Vec<u8> = (0..RATE / 2)
        .flat_map(|n| {
            let phase = f64::from(n) * 440.0 / f64::from(RATE) * std::f64::consts::TAU;
            ((phase.sin() * 16_000.0) as i16).to_le_bytes()
        })
        .collect();
    let size = data.len() as u32;
    let mut file = Vec::new();
    file.extend(b"RIFF");
    file.extend((36 + size).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend(16u32.to_le_bytes());
    file.extend(1u16.to_le_bytes());
    file.extend(1u16.to_le_bytes());
    file.extend(RATE.to_le_bytes());
    file.extend((RATE * 2).to_le_bytes());
    file.extend(2u16.to_le_bytes());
    file.extend(16u16.to_le_bytes());
    file.extend(b"data");
    file.extend(size.to_le_bytes());
    file.extend(data);
    fs::write(path, file)?;
    Ok(())
}
