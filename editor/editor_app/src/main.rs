use std::{error::Error, process::ExitCode};

use editor_app::EditorApp;
use editor_tools::BuiltinTools;
use engine_core::{LogBuffer, logging};
use log::LevelFilter;
use sample_plugin::SamplePlugin;

/// The list of extensions built into this editor. The rest of the editor does
/// not know about any specific tool.
fn run(log: LogBuffer) -> Result<(), Box<dyn Error>> {
    EditorApp::new(log)
        .with_extension(&BuiltinTools)?
        .with_extension(&SamplePlugin)?
        .run()
}

fn main() -> ExitCode {
    let log = LogBuffer::default();
    if let Err(error) = logging::init(log.clone(), LevelFilter::Info) {
        eprintln!("could not set up logging: {error}");
    }
    match run(log) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            log::error!("{error}");
            ExitCode::FAILURE
        }
    }
}
