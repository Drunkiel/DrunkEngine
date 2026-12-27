use std::{path::Path, process::Command, thread};

/// Opens a file with the program that the system uses for it.
pub fn open(path: &Path) {
    let mut command = if cfg!(windows) {
        let mut command = Command::new("explorer");
        command.arg(path);
        command
    } else {
        let program = if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        let mut command = Command::new(program);
        command.arg(path);
        command
    };
    match command.spawn() {
        Ok(mut process) => {
            // Waiting releases the process once it has ended.
            thread::spawn(move || process.wait());
        }
        Err(error) => log::error!("could not open {}: {error}", path.display()),
    }
}
