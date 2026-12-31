//! Finds the .NET installation. Also used by the build script.

use std::{
    env,
    env::consts::EXE_SUFFIX,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

/// The folder with the `dotnet` program.
pub fn find_root() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    candidates.extend(env::var_os("DOTNET_ROOT").map(PathBuf::from));
    if let Some(path) = env::var_os("PATH") {
        for folder in env::split_paths(&path) {
            // Usually a link to the program in the installation.
            if let Ok(program) = folder.join(format!("dotnet{EXE_SUFFIX}")).canonicalize() {
                candidates.extend(program.parent().map(Path::to_owned));
            }
        }
    }
    if let Ok(location) = fs::read_to_string("/etc/dotnet/install_location") {
        candidates.push(PathBuf::from(location.trim()));
    }
    candidates.extend(
        [
            "/usr/share/dotnet",
            "/usr/lib/dotnet",
            "/usr/local/share/dotnet",
            r"C:\Program Files\dotnet",
        ]
        .map(PathBuf::from),
    );
    candidates.extend(env::var_os("HOME").map(|home| Path::new(&home).join(".dotnet")));
    candidates
        .into_iter()
        .find(|root| root.join("host/fxr").is_dir())
}

/// The folder of the newest version whose name starts with `prefix`.
#[allow(dead_code, reason = "the build script does not need it")]
pub fn newest(folder: &Path, prefix: &str) -> Option<PathBuf> {
    let versions = fs::read_dir(folder).ok()?;
    let name = |path: &PathBuf| {
        path.file_name()
            .map(|name| name.to_string_lossy().into_owned())
    };
    versions
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| name(path).is_some_and(|name| name.starts_with(prefix)))
        .max_by_key(|path| {
            let name = name(path).unwrap_or_default();
            let numbers = name.split(['.', '-']).map(|part| part.parse().unwrap_or(0));
            numbers.collect::<Vec<u32>>()
        })
}

pub fn executable(root: &Path) -> PathBuf {
    root.join(format!("dotnet{EXE_SUFFIX}"))
}

/// The `dotnet` program with English messages and no data collection.
pub fn command(root: &Path) -> Command {
    let mut command = Command::new(executable(root));
    command
        .env("DOTNET_ROOT", root)
        .env("DOTNET_CLI_TELEMETRY_OPTOUT", "1")
        .env("DOTNET_CLI_UI_LANGUAGE", "en")
        .env("DOTNET_NOLOGO", "1")
        .env("DOTNET_SKIP_FIRST_TIME_EXPERIENCE", "1");
    command
}
