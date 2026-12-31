use std::{fs, io, path::Path};

use serde::{Serialize, de::DeserializeOwned};

use crate::{ProjectError, storage};

/// Reads a JSON file. Returns `None` if it does not exist.
pub fn read_json<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, ProjectError> {
    let text = match storage::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(source) => return Err(io_error(path, source)),
    };
    serde_json::from_str(&text)
        .map(Some)
        .map_err(|source| ProjectError::Json {
            path: path.to_owned(),
            source,
        })
}

/// Writes a JSON file, creating missing folders.
///
/// Writes to a temporary file first, so that a crash cannot leave a half
/// written file behind.
pub fn write_json(path: &Path, value: &impl Serialize) -> Result<(), ProjectError> {
    let mut text = serde_json::to_string_pretty(value).map_err(|source| ProjectError::Json {
        path: path.to_owned(),
        source,
    })?;
    text.push('\n');
    if storage::is_packed(path) {
        return Err(io_error(path, io::ErrorKind::ReadOnlyFilesystem.into()));
    }
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).map_err(|source| io_error(folder, source))?;
    }
    let temporary = path.with_extension("tmp~");
    fs::write(&temporary, text).map_err(|source| io_error(&temporary, source))?;
    fs::rename(&temporary, path).map_err(|source| io_error(path, source))
}

pub(crate) fn io_error(path: &Path, source: io::Error) -> ProjectError {
    ProjectError::Io {
        path: path.to_owned(),
        source,
    }
}
