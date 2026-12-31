//! The program that games are made of. It is compiled like the engine itself, so that it always
//! belongs to the same version.

use std::{
    env::{self, consts::EXE_SUFFIX},
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Mutex, PoisonError},
    thread,
};

use serde_json::Value;

use crate::State;

const PLAYER: &str = "game_player";

/// The source of the engine. It does not exist if the editor was copied to another computer.
fn engine_source() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Uses the player next to the editor if the source of the engine is missing.
pub fn find_or_build(development: bool, state: &State) -> Result<PathBuf, String> {
    let source = engine_source();
    if source.join("Cargo.toml").is_file() {
        return build(&source, development, state);
    }
    let editor = env::current_exe().map_err(|error| error.to_string())?;
    let player = editor.with_file_name(format!("{PLAYER}{EXE_SUFFIX}"));
    if player.is_file() {
        return Ok(player);
    }
    Err(format!(
        "There is no player. Put {PLAYER} next to the editor, or keep the source of the engine."
    ))
}

fn build(source: &Path, development: bool, state: &State) -> Result<PathBuf, String> {
    // Set by cargo if it has started the editor.
    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut command = Command::new(cargo);
    command
        .args(["build", "--package", PLAYER])
        .args(["--message-format", "json-render-diagnostics"])
        // The source can have settings for cargo.
        .current_dir(source)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if !development {
        command.arg("--release");
    }
    let mut child = command
        .spawn()
        .map_err(|error| format!("Could not run cargo, which compiles the player: {error}"))?;
    let (output, messages) = (child.stdout.take(), child.stderr.take());
    let (Some(output), Some(messages)) = (output, messages) else {
        return Err("Could not read the output of cargo.".to_owned());
    };
    let child = Mutex::new(child);
    let mut errors = String::new();
    let output = thread::scope(|scope| {
        let output = scope.spawn(move || {
            let mut text = String::new();
            // A part of the text is as good as none.
            let _ = BufReader::new(output).read_to_string(&mut text);
            text
        });
        let mut count = 0.0;
        for line in BufReader::new(messages).lines().map_while(Result::ok) {
            if let Some(library) = line.trim().strip_prefix("Compiling ") {
                count += 1.0;
                let library = library.split(' ').next().unwrap_or_default();
                let text = format!("Compiling the player ({library})");
                // How many there are is not known, so the bar gets slower and slower.
                let fraction = 0.05 + 0.6 * (1.0 - 1.0 / (1.0 + count / 150.0));
                if state.step(text, fraction).is_err() {
                    let mut child = child.lock().unwrap_or_else(PoisonError::into_inner);
                    // It may just have ended.
                    let _ = child.kill();
                    break;
                }
            } else {
                errors += &line;
                errors.push('\n');
            }
        }
        output.join().unwrap_or_default()
    });
    let mut child = child.into_inner().unwrap_or_else(PoisonError::into_inner);
    let status = child.wait().map_err(|error| error.to_string())?;
    state.step("Compiling the player", 0.65)?;
    if !status.success() {
        return Err(format!(
            "The player could not be compiled:\n{}",
            errors.trim()
        ));
    }
    let messages = output
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok());
    let programs = messages.filter_map(|message| {
        let is_player = message["target"]["name"] == PLAYER;
        let program = message["executable"].as_str().filter(|_| is_player);
        program.map(PathBuf::from)
    });
    let program = programs.reduce(|_, last| last);
    program.ok_or_else(|| "The compiled player was not found.".to_owned())
}
