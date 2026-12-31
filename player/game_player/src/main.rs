//! Runs a finished game: a window with its picture, its input and its sounds. The files of the
//! game are in the folder next to the program, see `engine_build`.

// Windows would open a console next to the game.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod files;

use std::{error::Error, process::ExitCode};

use engine_core::{LogBuffer, logging};
use engine_game::GamePlugin;
use log::LevelFilter;
use sample_plugin::SamplePlugin;

/// The components and systems in Rust besides those of the engine. Must be the same as in
/// `editor_app`, or objects in games lack them.
fn plugins() -> [&'static dyn GamePlugin; 1] {
    [&SamplePlugin]
}

fn run() -> Result<(), Box<dyn Error>> {
    let files = files::GameFiles::find()?;
    app::run(files, &plugins())
}

fn main() -> ExitCode {
    if let Err(error) = logging::init(LogBuffer::default(), LevelFilter::Info) {
        eprintln!("could not set up logging: {error}");
    }
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            log::error!("{error}");
            ExitCode::FAILURE
        }
    }
}
