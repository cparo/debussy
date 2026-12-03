//! Debussy: opens a project and its window, playing through the default output device, or
//! without a project the start screen, to create or open one; projects double-clicked in the
//! Finder open in the window.
//! Command-line import and export stand in until the interface has them (#64, ADR-0057).

#![forbid(unsafe_code)]
// A release build opens no console window on Windows (ADR-0215). A debug build keeps its console.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod args;
mod audio;
mod dialogs;
mod export_settings;
mod launcher;
mod midi_out;
mod platform;
mod project;
mod services;

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

use anyhow::{Context, Result};
use platform::console::Console;
use platform::{documents, folders};

fn main() -> Result<()> {
    let mut console = Console::attach();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = catch_unwind(AssertUnwindSafe(|| run(&args, &mut console)));
    // Where nothing printed is seen, Debussy would just not be there (ADR-0217).
    if !console.can_print() && args::opens_window(&args) {
        match &result {
            Ok(Ok(())) => {}
            Ok(Err(error)) => dialogs::show_startup_error(&format!("{error:#}")),
            Err(panic) => dialogs::show_startup_error(&format!(
                "Debussy had to stop because of a fault in it: {}",
                panic_text(panic.as_ref())
            )),
        }
    }
    result.unwrap_or_else(|panic| resume_unwind(panic))
}

/// What a panic said.
fn panic_text(panic: &(dyn Any + Send)) -> &str {
    panic
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| panic.downcast_ref::<&str>().copied())
        .unwrap_or("no reason was given")
}

/// Does what `args`, the arguments after the program name, ask for.
fn run(args: &[String], console: &mut Console) -> Result<()> {
    let args = args::parse(args.iter().cloned())?;
    let settings_path =
        folders::settings_path().context("the folder for the app settings could not be found")?;
    // Looked for once; MP3 export is offered only if it is found (ADR-0129).
    let lame = import_export::Lame::probe(&folders::lame_candidates());
    let launcher = launcher::AppLauncher::new(settings_path, folders::projects_dir(), lame.clone());
    let app = match &args.project {
        Some(path) => {
            let (mut bundle, mut session) = project::open_or_create(path, args.sample_rate)?;
            if !args.imports.is_empty() {
                project::import_files(&mut bundle, &mut session, &args.imports)?;
            }
            if let Some(path) = &args.export {
                let format = project::format_for_path(path, args.bitrate)?;
                project::export_state(
                    &bundle,
                    session.state(),
                    path,
                    format,
                    args.mono,
                    lame.as_ref(),
                )?;
                println!("exported {}", path.display());
                return Ok(());
            }
            let start = launcher.ready(bundle, session)?;
            // Absolute, to match the paths the Finder sends. It is only compared, never shown: on
            // Windows it starts `\\?\`.
            let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.clone());
            Some((start(), path))
        }
        None => None,
    };
    // Projects double-clicked in the Finder, at launch or later (ADR-0132).
    let requests = debussy_ui::OpenRequests::new();
    documents::on_open_documents(requests.sender())
        .context("listening for documents opened from the Finder")?;
    // From here the window says what there is to say, and lives on if the console closes.
    console.leave();
    debussy_ui::run(Box::new(launcher), app, requests)
        .map_err(|e| anyhow::anyhow!("the window failed: {e}"))
}
