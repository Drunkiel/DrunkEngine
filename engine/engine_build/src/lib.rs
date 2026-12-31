//! Turns a project into a game that runs without the editor:
//!
//! ```text
//! My Game                    the program, `game_player` under another name
//! My Game_Data/
//! ├── game.pack              scenes, assets and settings
//! ├── Managed/               the compiled scripts and the C# part of the engine
//! └── DotNet/                the .NET runtime, if it is included
//! ```
//!
//! Games are built for the system that the editor runs on, see [`Platform`].

mod player;

use std::{
    env::consts::EXE_SUFFIX,
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    thread,
    time::{Duration, Instant},
};

use engine_project::{
    Project, SettingsSection,
    assets::meta_path,
    read_json,
    sections::{BuildScene, BuildSettings, PresetSettings, SplashSettings},
    storage, write_json,
};
use engine_scripting::{ScriptProject, dotnet_files, write_engine_files};

/// The names of the files that `game_player` looks for.
pub const DATA_SUFFIX: &str = "_Data";
pub const PACK_FILE: &str = "game.pack";
pub const MANAGED_FOLDER: &str = "Managed";
pub const DOTNET_FOLDER: &str = "DotNet";
/// Of the image for the splash screen in the pack, which keeps its extension.
pub const LOGO_NAME: &str = "logo";

/// Files in `Assets` that games do not need: scripts, which are compiled, presets, and what
/// other programs make assets from.
const SKIPPED: [&str; 8] = ["cs", "preset", "blend", "blend1", "psd", "kra", "xcf", "md"];

/// The system that a game is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Linux,
    Windows,
    /// Anything else that the engine happens to run on.
    Other,
}

impl Platform {
    /// Only this one can be built for. Others would need their compiler and .NET.
    pub const CURRENT: Self = if cfg!(target_os = "linux") {
        Self::Linux
    } else if cfg!(windows) {
        Self::Windows
    } else {
        Self::Other
    };

    pub fn name(self) -> &'static str {
        match self {
            Self::Linux => "Linux",
            Self::Windows => "Windows",
            Self::Other => "This Computer",
        }
    }
}

/// What to build.
#[derive(Clone, Debug)]
pub struct BuildRequest {
    pub project: PathBuf,
    /// That of the game.
    pub name: String,
    pub settings: BuildSettings,
    /// `None` if the game has no scripts.
    pub scripts: Option<ScriptProject>,
}

impl BuildRequest {
    /// The folder of the finished game.
    pub fn output_folder(&self) -> PathBuf {
        let folder = self.project.join(self.settings.output_folder.trim());
        folder.join(Platform::CURRENT.name())
    }

    fn check(&self) -> Result<(), String> {
        let output = self.output_folder();
        if output.starts_with(self.project.join("Assets")) {
            return Err("The output folder must not be inside of Assets.".to_owned());
        }
        let scenes = self.settings.enabled_scenes();
        if scenes.is_empty() {
            return Err("Add a scene to the list first.".to_owned());
        }
        for scene in scenes {
            if !self.scene_file(&scene).is_file() {
                return Err(format!("The scene `{}` does not exist.", scene.path));
            }
        }
        let (program, data) = self.output_files();
        if (program.exists() || data.exists()) && !data.join(PACK_FILE).is_file() {
            return Err(format!(
                "{} contains other files with the name of the game. Choose another folder.",
                output.display()
            ));
        }
        Ok(())
    }

    fn scene_file(&self, scene: &BuildScene) -> PathBuf {
        self.project.join("Assets").join(&scene.path)
    }

    /// The program and the folder with its data.
    fn output_files(&self) -> (PathBuf, PathBuf) {
        let forbidden = |c: char| c.is_control() || r#"/\:*?"<>|"#.contains(c);
        let name = self.name.replace(forbidden, "_");
        let name = match name.trim_matches([' ', '.']) {
            "" => "Game",
            name => name,
        };
        let folder = self.output_folder();
        (
            folder.join(format!("{name}{EXE_SUFFIX}")),
            folder.join(format!("{name}{DATA_SUFFIX}")),
        )
    }
}

/// A finished game.
#[derive(Clone, Debug)]
pub struct BuiltGame {
    pub program: PathBuf,
    /// Of all files, in bytes.
    pub size: u64,
    pub time: Duration,
}

#[derive(Clone, Debug, Default)]
pub struct BuildProgress {
    pub text: String,
    /// From 0 to 1.
    pub fraction: f32,
}

/// A build that runs in a thread.
pub struct BuildTask {
    state: Arc<State>,
    result: Receiver<Result<BuiltGame, String>>,
}

#[derive(Default)]
struct State {
    progress: Mutex<BuildProgress>,
    is_cancelled: AtomicBool,
}

impl State {
    /// Fails if the user has cancelled the build.
    fn step(&self, text: impl Into<String>, fraction: f32) -> Result<(), String> {
        if self.is_cancelled.load(Ordering::Relaxed) {
            return Err("The build was cancelled.".to_owned());
        }
        let text = text.into();
        *self.progress.lock().unwrap_or_else(PoisonError::into_inner) =
            BuildProgress { text, fraction };
        Ok(())
    }
}

impl BuildTask {
    pub fn start(request: BuildRequest) -> Self {
        let state = Arc::new(State::default());
        let (sender, result) = mpsc::channel();
        let shared = state.clone();
        thread::spawn(move || {
            // Fails only if the editor has been closed.
            let _ = sender.send(build(&request, &shared));
        });
        Self { state, result }
    }

    pub fn progress(&self) -> BuildProgress {
        let progress = self.state.progress.lock();
        progress.unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// The build ends soon after this.
    pub fn cancel(&self) {
        self.state.is_cancelled.store(true, Ordering::Relaxed);
    }

    /// `None` while it is running.
    pub fn result(&self) -> Option<Result<BuiltGame, String>> {
        match self.result.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("The build has stopped.".to_owned())),
        }
    }
}

fn build(request: &BuildRequest, state: &State) -> Result<BuiltGame, String> {
    let start = Instant::now();
    request.check()?;
    state.step("Compiling the player", 0.05)?;
    let player = player::find_or_build(request.settings.development, state)?;
    build_with_player(request, &player, state, start)
}

fn build_with_player(
    request: &BuildRequest,
    player: &Path,
    state: &State,
    start: Instant,
) -> Result<BuiltGame, String> {
    let (program, data) = request.output_files();
    // The game before stays complete until the new one is.
    let new_data = with_suffix(&data, ".new~");
    let new_program = with_suffix(&program, ".new~");
    let result = (|| {
        remove_folder(&new_data)?;
        fs::create_dir_all(&new_data).map_err(|error| describe(&new_data, &error))?;
        write_scripts(request, &new_data, state)?;
        state.step("Packing the assets", 0.9)?;
        write_data(request, &new_data)?;
        copy(player, &new_program)?;
        state.step("Finishing", 0.98)?;
        remove_folder(&data)?;
        fs::rename(&new_data, &data).map_err(|error| describe(&data, &error))?;
        fs::rename(&new_program, &program).map_err(|error| describe(&program, &error))
    })();
    if let Err(error) = result {
        // What cannot be removed is replaced by the next build.
        let _ = fs::remove_dir_all(&new_data);
        let _ = fs::remove_file(&new_program);
        return Err(error);
    }
    let files = storage::files_in(&data)
        .into_iter()
        .chain([program.clone()]);
    let sizes = files.filter_map(|file| Some(fs::metadata(file).ok()?.len()));
    Ok(BuiltGame {
        program,
        size: sizes.sum(),
        time: start.elapsed(),
    })
}

fn write_scripts(request: &BuildRequest, data: &Path, state: &State) -> Result<(), String> {
    let Some(scripts) = &request.scripts else {
        return Ok(());
    };
    state.step("Compiling the scripts", 0.7)?;
    let development = request.settings.development;
    let managed = data.join(MANAGED_FOLDER);
    let result = scripts.build_game(&managed, development)?;
    if !result.success {
        let errors = result.messages.iter().filter(|message| message.is_error);
        let errors: Vec<_> = errors.map(|message| message.text.as_str()).collect();
        return Err(format!("The scripts have errors:\n{}", errors.join("\n")));
    }
    if !development {
        // Only helps to find errors, and contains paths of this computer.
        let _ = fs::remove_file(managed.join("Scripts.pdb"));
    }
    write_engine_files(&managed, development).map_err(|error| describe(&managed, &error))?;
    if request.settings.include_dotnet {
        state.step("Copying .NET", 0.85)?;
        for (source, name) in dotnet_files()? {
            copy(&source, &data.join(DOTNET_FOLDER).join(name))?;
        }
    }
    Ok(())
}

/// Puts everything together that the game reads.
fn write_data(request: &BuildRequest, data: &Path) -> Result<(), String> {
    let project = &request.project;
    let in_project = |path: PathBuf| {
        let name = path.strip_prefix(project).unwrap_or(&path).to_owned();
        (path, name)
    };
    let scenes = request.settings.enabled_scenes();
    let scene_files: Vec<_> = scenes
        .iter()
        .map(|scene| request.scene_file(scene))
        .collect();
    let mut files = vec![in_project(project.join("project.json"))];
    let assets = storage::files_in(&project.join("Assets")).into_iter();
    let assets = assets.filter(|path| {
        // Import settings belong to a file with the same name.
        let is_meta = path
            .extension()
            .is_some_and(|extension| extension == "meta");
        let asset = if is_meta {
            path.with_extension("")
        } else {
            path.clone()
        };
        let extension = asset.extension().unwrap_or_default().to_string_lossy();
        let is_scene = extension == engine_project::assets::SCENE_EXTENSION;
        !SKIPPED.contains(&extension.to_lowercase().as_str())
            && (!is_scene || scene_files.contains(&asset))
    });
    files.extend(assets.map(in_project));
    if let Some(logo) = find_logo(project)? {
        let mut name = PathBuf::from(LOGO_NAME);
        name.set_extension(logo.extension().unwrap_or_default());
        files.push((logo, name));
    }
    let own = [BuildSettings::ID, PresetSettings::ID].map(|id| format!("{id}.json"));
    let settings = storage::files_in(&project.join("ProjectSettings")).into_iter();
    let settings = settings.filter(|path| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        name.ends_with(".json") && !own.contains(&name.into_owned())
    });
    files.extend(settings.map(in_project));

    // Only the scenes, because players need not know the folders of this computer.
    let build = BuildSettings {
        scenes,
        ..Default::default()
    };
    let build_file = data.join(&own[0]);
    write_json(&build_file, &build).map_err(|error| error.to_string())?;
    files.push((
        build_file.clone(),
        Path::new("ProjectSettings").join(&own[0]),
    ));
    let pack = data.join(PACK_FILE);
    storage::write_pack(&pack, &files).map_err(|error| error.to_string())?;
    fs::remove_file(&build_file).map_err(|error| describe(&build_file, &error))
}

/// The image on the splash screen, if there is one and it is used.
fn find_logo(project: &Path) -> Result<Option<PathBuf>, String> {
    #[derive(serde::Deserialize)]
    struct Meta {
        id: u64,
    }
    let project = Project::open(project).map_err(|error| error.to_string());
    let mut project = project?;
    let splash = project.settings.get::<SplashSettings>();
    let splash = splash.map_err(|error| error.to_string())?;
    if !splash.enabled || !splash.show_logo || splash.logo == 0 {
        return Ok(None);
    }
    let mut files = storage::files_in(&project.assets_folder()).into_iter();
    let logo = files.find(|path| {
        // Files without import settings cannot be the logo.
        let meta = read_json::<Meta>(&meta_path(path));
        meta.is_ok_and(|meta| meta.is_some_and(|meta| meta.id == splash.logo))
    });
    let logo = logo.ok_or("The logo for the splash screen does not exist any more.")?;
    Ok(Some(logo))
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

fn describe(path: &Path, error: &io::Error) -> String {
    format!("{}: {error}", path.display())
}

fn remove_folder(path: &Path) -> Result<(), String> {
    match fs::remove_dir_all(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(describe(path, &error)),
        _ => Ok(()),
    }
}

/// Keeps the permissions, such as that to run it.
fn copy(source: &Path, target: &Path) -> Result<(), String> {
    if let Some(folder) = target.parent() {
        fs::create_dir_all(folder).map_err(|error| describe(folder, &error))?;
    }
    let copied = fs::copy(source, target);
    copied.map(|_| ()).map_err(|error| describe(source, &error))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestFolder(PathBuf);

    impl TestFolder {
        fn new(name: &str) -> Self {
            let id = std::process::id();
            let path = std::env::temp_dir().join(format!("engine_build_{name}_{id}"));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn write(&self, name: &str, text: &str) {
            let path = self.0.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
    }

    impl Drop for TestFolder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn scene(path: &str, enabled: bool) -> BuildScene {
        BuildScene {
            path: path.to_owned(),
            enabled,
        }
    }

    fn request(folder: &TestFolder) -> BuildRequest {
        folder.write("project.json", r#"{"format_version": 1, "name": "Test"}"#);
        for name in [
            "Main.scene",
            "Sub/Level.scene",
            "Unused.scene",
            "a.mat",
            "a.mat.meta",
        ] {
            folder.write(&format!("Assets/{name}"), name);
        }
        for name in ["Player.cs", "Player.cs.meta", "Tree.blend", "b.preset"] {
            folder.write(&format!("Assets/{name}"), name);
        }
        folder.write("ProjectSettings/time.json", "{}");
        folder.write("ProjectSettings/build.json", "{}");
        folder.write("player", "program");
        BuildRequest {
            project: folder.0.clone(),
            name: "My: Game".to_owned(),
            settings: BuildSettings {
                scenes: vec![
                    scene("Main.scene", true),
                    scene("Unused.scene", false),
                    scene("Sub/Level.scene", true),
                ],
                ..Default::default()
            },
            scripts: None,
        }
    }

    fn run(folder: &TestFolder, request: &BuildRequest) -> Result<BuiltGame, String> {
        let player = folder.0.join("player");
        request.check()?;
        build_with_player(request, &player, &State::default(), Instant::now())
    }

    #[test]
    fn games_contain_only_what_they_need() {
        let folder = TestFolder::new("contents");
        let request = request(&folder);
        let game = run(&folder, &request).unwrap();
        assert!(game.program.ends_with(format!("My_ Game{EXE_SUFFIX}")));
        let data = game.program.with_file_name("My_ Game_Data");
        let root = folder.0.join("mounted");
        storage::mount(&data.join(PACK_FILE), &root).unwrap();
        let files = storage::files_in(&root).into_iter().map(|file| {
            let name = file.strip_prefix(&root).unwrap().to_string_lossy();
            name.replace('\\', "/")
        });
        let files: Vec<_> = files.collect();
        let expected = [
            "Assets/Main.scene",
            "Assets/Sub/Level.scene",
            "Assets/a.mat",
            "Assets/a.mat.meta",
            "ProjectSettings/build.json",
            "ProjectSettings/time.json",
            "project.json",
        ];
        assert_eq!(files, expected);
        let mut project = engine_project::Project::open(&root).unwrap();
        let build: BuildSettings = project.settings.get().unwrap();
        assert_eq!(build.scenes.len(), 2);
        assert_eq!(build.scenes[1].name(), "Level");
        // A second build replaces the first one and leaves nothing behind.
        run(&folder, &request).unwrap();
        assert_eq!(fs::read_dir(request.output_folder()).unwrap().count(), 2);
    }

    #[test]
    fn files_of_others_are_not_replaced() {
        let folder = TestFolder::new("others");
        let mut request = request(&folder);
        folder.write(
            &format!("Builds/{}/My_ Game_Data/diary", Platform::CURRENT.name()),
            "",
        );
        assert!(run(&folder, &request).unwrap_err().contains("other files"));
        request.settings.output_folder = "Assets/Builds".to_owned();
        assert!(run(&folder, &request).unwrap_err().contains("Assets"));
        request.settings.output_folder = "Other".to_owned();
        request.settings.scenes = vec![scene("Missing.scene", true)];
        assert!(run(&folder, &request).unwrap_err().contains("Missing"));
        request.settings.scenes.clear();
        assert!(run(&folder, &request).is_err());
    }
}
