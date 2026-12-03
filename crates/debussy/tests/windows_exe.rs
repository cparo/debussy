//! What is inside `debussy.exe`: its icon and version details, and the libraries it needs
//! (`docs/architecture/platform.md` "Windows program"). The tests of the code that writes the first two
//! run here too, on every system, as a build script's own do not.

#[path = "../windows/resources.rs"]
mod resources;

/// The libraries `program`, the contents of a 64-bit Windows program, is linked to, in lower case:
/// those loaded as it starts, and those loaded when first called.
#[cfg(windows)]
fn libraries(program: &[u8]) -> Option<Vec<String>> {
    let word = |at: usize| Some(u16::from_le_bytes(*program.get(at..)?.first_chunk()?) as usize);
    let long = |at: usize| Some(u32::from_le_bytes(*program.get(at..)?.first_chunk()?) as usize);
    let header = long(0x3C)?;
    let optional = header + 24;
    // "PE", and the 64-bit kind of optional header.
    if program.get(header..header + 4)? != b"PE\0\0" || word(optional)? != 0x20B {
        return None;
    }
    let sections = optional + word(header + 20)?;
    // Where the file holds what is loaded at `address`.
    let place = |address: usize| {
        (0..word(header + 6)?).find_map(|n| {
            let section = sections + 40 * n;
            let offset = address.checked_sub(long(section + 12)?)?;
            (offset < long(section + 16)?).then_some(long(section + 20)? + offset)
        })
    };
    let mut found = Vec::new();
    // The data directory's number, the size of one entry of that table, and the library name's place
    // in it.
    for (directory, size, name) in [(1, 20, 12), (13, 32, 4)] {
        let table = long(optional + 112 + 8 * directory)?;
        if table == 0 {
            continue;
        }
        let mut entry = place(table)?;
        while long(entry + name)? != 0 {
            let text = program.get(place(long(entry + name)?)?..)?;
            let text = text.split(|&b| b == 0).next()?;
            found.push(String::from_utf8_lossy(text).to_ascii_lowercase());
            entry += size;
        }
    }
    found.sort();
    Some(found)
}

/// A PC has no Visual C++ runtime unless another program brought it, and Windows N editions have no
/// Media Foundation. A program linked to a library that is missing does not start.
#[cfg(windows)]
#[test]
fn test_the_program_needs_only_libraries_every_windows_has()
-> Result<(), Box<dyn std::error::Error>> {
    let found = libraries(&std::fs::read(env!("CARGO_BIN_EXE_debussy"))?).ok_or("not read")?;
    println!("linked to: {}", found.join(" "));
    assert!(found.iter().any(|l| l == "kernel32.dll"));
    for library in &found {
        let runtime = ["vcruntime", "msvcp", "msvcr", "ucrtbase", "api-ms-win-crt-"];
        let absent = ["mf.dll", "mfplat.dll", "mfreadwrite.dll", "avrt.dll"];
        assert!(
            !runtime.iter().any(|r| library.starts_with(r)) && !absent.contains(&library.as_str()),
            "{library}"
        );
    }
    Ok(())
}

/// `exe_details.ps1` reads the program as the Explorer does.
#[cfg(windows)]
#[test]
fn test_windows_finds_the_icon_and_the_version_details() -> Result<(), Box<dyn std::error::Error>> {
    let here = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut command = std::process::Command::new("powershell");
    command
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
        ])
        .arg("-File")
        .arg(here.join("tests/exe_details.ps1"))
        .env("DEBUSSY_EXE", env!("CARGO_BIN_EXE_debussy"))
        .env("DEBUSSY_ICON", here.join("windows/debussy.ico"));
    let run = command.output()?;
    let out = String::from_utf8_lossy(&run.stdout);
    println!("{out}");
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let version = env!("CARGO_PKG_VERSION");
    for line in [
        "FileDescription=Debussy".to_string(),
        "ProductName=Debussy".to_string(),
        "OriginalFilename=debussy.exe".to_string(),
        format!("FileVersion={version}"),
        format!("ProductVersion={version}"),
        format!("numbers={version}.0 {version}.0"),
        "LegalCopyright=Copyright (c) 2026 Chris Paro and the Debussy contributors".to_string(),
    ] {
        assert!(out.lines().any(|l| l == line), "{line:?} is not there");
    }
    for size in [16, 20, 24, 32, 40, 48, 64, 256] {
        let line = format!("icon {size}=same");
        assert!(out.lines().any(|l| l == line), "{line:?} is not there");
    }
    Ok(())
}
