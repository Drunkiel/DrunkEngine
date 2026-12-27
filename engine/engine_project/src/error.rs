use std::{error::Error, fmt, io, path::PathBuf};

#[derive(Debug)]
#[non_exhaustive]
pub enum ProjectError {
    InvalidName(String),
    /// The folder for a new project exists and is not empty.
    FolderNotEmpty(PathBuf),
    /// A file or folder with this name exists already.
    AlreadyExists(PathBuf),
    /// Moving a file to the trash failed.
    Trash {
        path: PathBuf,
        source: trash::Error,
    },
    /// The folder has no project file.
    NotAProject(PathBuf),
    /// The project was saved by a newer version of the engine.
    UnsupportedVersion {
        found: u32,
        supported: u32,
    },
    Io {
        path: PathBuf,
        source: io::Error,
    },
    Json {
        path: PathBuf,
        source: serde_json::Error,
    },
}

impl fmt::Display for ProjectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidName(name) => {
                write!(f, "`{name}` cannot be used as a name")
            }
            Self::FolderNotEmpty(path) => {
                write!(f, "{} already exists and is not empty", path.display())
            }
            Self::AlreadyExists(path) => write!(f, "{} already exists", path.display()),
            Self::Trash { path, source } => {
                write!(
                    f,
                    "could not move {} to the trash: {source}",
                    path.display()
                )
            }
            Self::NotAProject(path) => {
                write!(f, "{} does not contain a project", path.display())
            }
            Self::UnsupportedVersion { found, supported } => write!(
                f,
                "it uses format version {found}, but this engine supports only {supported}"
            ),
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
            Self::Json { path, source } => {
                write!(f, "{} has invalid contents: {source}", path.display())
            }
        }
    }
}

impl Error for ProjectError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Json { source, .. } => Some(source),
            Self::Trash { source, .. } => Some(source),
            _ => None,
        }
    }
}
