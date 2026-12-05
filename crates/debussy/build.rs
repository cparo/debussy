//! Puts the icon and the version details into `debussy.exe` (ADR-0219). For any target but Windows
//! with Microsoft's linker, it does nothing.

#![forbid(unsafe_code)]

#[path = "windows/resources.rs"]
mod resources;

use std::env;
use std::error::Error;
use std::fs;
use std::path::Path;

use resources::{Details, resource_file};

const ICON: &str = "windows/debussy.ico";
/// Holds the copyright line.
const LICENSE: &str = "../../LICENSE-MIT";

fn main() -> Result<(), Box<dyn Error>> {
    // Cargo runs a build script again when the script changes, or any file it names here.
    println!("cargo::rerun-if-changed=build.rs");
    // The system being built for, which is not always the one this runs on.
    let target = |part: &str| env::var(format!("CARGO_CFG_TARGET_{part}"));
    if target("OS")? != "windows" || target("ENV")? != "msvc" {
        return Ok(());
    }
    println!("cargo::rerun-if-changed={ICON}");
    println!("cargo::rerun-if-changed={LICENSE}");

    let license = fs::read_to_string(LICENSE)?;
    let copyright = license
        .lines()
        .find(|line| line.starts_with("Copyright"))
        .ok_or("the licence has no copyright line")?;
    let file = resource_file(
        &fs::read(ICON)?,
        &Details {
            version: &env::var("CARGO_PKG_VERSION")?,
            product: "Debussy",
            file: "debussy.exe",
            copyright,
        },
    )?;
    let path = Path::new(&env::var("OUT_DIR")?).join("debussy.res");
    fs::write(&path, file)?;
    // For the program only. A library or another crate's program does not get it.
    println!("cargo::rustc-link-arg-bins={}", path.display());
    Ok(())
}
