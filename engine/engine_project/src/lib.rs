//! Projects and their settings.
//!
//! A project is a folder:
//!
//! ```text
//! MyGame/
//! ├── project.json             name and format version
//! ├── Assets/                  scenes and other files of the game
//! └── ProjectSettings/
//!     ├── player.json          one file per section
//!     └── ...
//! ```
//!
//! A settings section is a type that implements [`SettingsSection`]. Plugins
//! define their own the same way as the engine does in [`sections`].

pub mod assets;
mod error;
mod files;
mod project;
pub mod sections;
mod settings;
pub mod storage;
#[cfg(test)]
mod test_folder;

pub use error::ProjectError;
pub use files::{read_json, write_json};
pub use project::Project;
pub use settings::{ProjectSettings, SettingsSection};
