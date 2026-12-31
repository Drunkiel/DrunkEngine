use std::{
    env::{self, consts::EXE_SUFFIX},
    error::Error,
    fs,
    path::{Path, PathBuf},
};

use engine_build::{DATA_SUFFIX, DOTNET_FOLDER, LOGO_NAME, MANAGED_FOLDER, PACK_FILE};
use engine_project::{Project, sections::PlayerSettings, storage};
use engine_scene::engine_assets::TextureAsset;

/// The files of the game.
pub struct GameFiles {
    pub project: Project,
    /// The compiled scripts. `None` if there are none.
    pub scripts: Option<PathBuf>,
    /// The .NET that belongs to the game, if there is one.
    pub dotnet: Option<PathBuf>,
}

impl GameFiles {
    pub fn find() -> Result<Self, Box<dyn Error>> {
        let program = env::current_exe()?;
        let data = data_folder(&program).ok_or_else(|| {
            let name = program.display();
            format!("the folder with the files of the game is missing next to {name}")
        })?;
        // The files seem to be in this folder.
        let root = data.join("Game");
        let pack = data.join(PACK_FILE);
        storage::mount(&pack, &root).map_err(|error| format!("{}: {error}", pack.display()))?;
        let existing = |path: PathBuf| path.is_dir().then_some(path);
        Ok(Self {
            project: Project::open(&root)?,
            scripts: existing(data.join(MANAGED_FOLDER)),
            dotnet: existing(data.join(DOTNET_FOLDER)),
        })
    }
}

impl GameFiles {
    /// The logo for the splash screen. It is not part of the assets, so that it can be seen
    /// before they are loaded.
    pub fn logo(&self) -> Option<TextureAsset> {
        let files = storage::files_in(self.project.root());
        let mut logos = files.into_iter().filter(|path| {
            path.parent() == Some(self.project.root())
                && path.file_stem().is_some_and(|name| name == LOGO_NAME)
        });
        // Nothing refers to it by its id.
        TextureAsset::from_file(0, logos.next()?, Default::default())
            .inspect_err(|error| log::error!("could not read the logo: {error}"))
            .ok()
    }
}

fn data_folder(program: &Path) -> Option<PathBuf> {
    let is_data = |path: &PathBuf| path.join(PACK_FILE).is_file();
    let name = program.file_name()?.to_string_lossy();
    let name = name.strip_suffix(EXE_SUFFIX).unwrap_or(&name);
    let expected = program.with_file_name(format!("{name}{DATA_SUFFIX}"));
    if is_data(&expected) {
        return Some(expected);
    }
    // The program may have been renamed.
    let entries = fs::read_dir(program.parent()?).ok()?.flatten();
    let mut folders = entries
        .map(|entry| entry.path())
        .filter(|path| path.to_string_lossy().ends_with(DATA_SUFFIX) && is_data(path));
    let folder = folders.next()?;
    folders.next().is_none().then_some(folder)
}

/// The place for messages, next to the other files of the player. Must be the same folder as
/// `Application.persistentDataPath` in C#.
pub fn log_file(player: &PlayerSettings) -> Option<PathBuf> {
    let from = |name| {
        env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    let folder = if cfg!(windows) {
        from("APPDATA")
    } else if cfg!(target_os = "macos") {
        from("HOME").map(|home| home.join("Library/Application Support"))
    } else {
        from("XDG_CONFIG_HOME").or_else(|| from("HOME").map(|home| home.join(".config")))
    };
    let folder = folder?.join(folder_name(&player.company_name));
    Some(
        folder
            .join(folder_name(&player.product_name))
            .join("Player.log"),
    )
}

/// Names can contain characters that folders cannot have.
fn folder_name(name: &str) -> String {
    let forbidden = |c: char| {
        let on_windows = c.is_control() || r#"<>|"*?"#.contains(c);
        matches!(c, '/' | '\\' | ':' | '\0') || (cfg!(windows) && on_windows)
    };
    let name = name.replace(forbidden, "_");
    match name.trim_matches([' ', '.']) {
        "" => "Unnamed".to_owned(),
        name => name.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renamed_games_find_their_data() {
        let folder = env::temp_dir().join(format!("game_player_{}", std::process::id()));
        let data = folder.join(format!("My 1.0 Game{DATA_SUFFIX}"));
        fs::create_dir_all(&data).unwrap();
        fs::write(data.join(PACK_FILE), "").unwrap();
        for name in ["My 1.0 Game", "Other"] {
            let program = folder.join(format!("{name}{EXE_SUFFIX}"));
            assert_eq!(data_folder(&program).as_ref(), Some(&data));
        }
        // Then it is not clear which one is meant.
        let second = folder.join(format!("Second{DATA_SUFFIX}"));
        fs::create_dir_all(&second).unwrap();
        fs::write(second.join(PACK_FILE), "").unwrap();
        assert_eq!(data_folder(&folder.join("Other")), None);
        fs::remove_dir_all(folder).unwrap();
    }
}
