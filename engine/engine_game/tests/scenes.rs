//! Scripts that change scenes and end the game. One test, because there is one .NET per process.

use std::{fs, path::PathBuf, sync::Arc, thread, time::Duration, time::Instant};

use engine_game::{FrameOutcome, Game, GameSettings, engine_components};
use engine_project::sections::BuildScene;
use engine_scene::{
    ObjectId, Scene, SceneFile,
    assets::Assets,
    bevy_ecs::schedule::Schedule,
    components::{Time, Transform},
    engine_assets::AssetLibrary,
};
use engine_scripting::ScriptStatus;

const SCRIPT: &str = r#"
using Engine;

public class Probe : MonoBehaviour
{
    static int loaded;
    static int destroyed;
    int frames;

    /// This is a signal for the process, which must not end it.
    static bool CanUseNull()
    {
        try
        {
            string none = null;
            return none.Length > 0;
        }
        catch (System.NullReferenceException)
        {
            return true;
        }
    }

    void Start()
    {
        loaded++;
        // The other scene has an object with the same id.
        bool isRight = CanUseNull() && SceneManager.GetActiveScene().name == gameObject.name
            && SceneManager.GetActiveScene().buildIndex == loaded - 1
            && SceneManager.sceneCountInBuildSettings == 2
            && !Application.isEditor && Application.version == "3.2.1";
        transform.position = new Vector3(loaded, destroyed, isRight ? 1f : 0f);
    }

    void Update()
    {
        frames++;
        if (frames < 2)
        {
            return;
        }
        if (loaded == 1)
        {
            SceneManager.LoadScene("Missing");
            SceneManager.LoadScene("Second");
        }
        else
        {
            Application.Quit();
        }
    }

    void OnDestroy() => destroyed++;
}
"#;

struct TestFolder(PathBuf);

impl Drop for TestFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn position(scene: &Scene) -> [f32; 3] {
    let transform = scene.component::<Transform>(ObjectId::from_raw(1));
    transform.map_or([f32::NAN; 3], |transform| transform.position.into())
}

#[test]
fn scripts_change_scenes_and_end_the_game() {
    let root = std::env::temp_dir().join(format!("engine_game_{}", std::process::id()));
    let folder = TestFolder(root.clone());
    let assets = folder.0.join("Assets");
    fs::create_dir_all(assets.join("Levels")).unwrap();
    fs::write(assets.join("Probe.cs"), SCRIPT).unwrap();
    for path in ["First.scene", "Levels/Second.scene"] {
        let name = path.rsplit('/').next().unwrap().trim_end_matches(".scene");
        let scene = format!(
            r#"{{"format_version": 5, "objects": [{{"id": 1, "name": "{name}", "active": true,
            "components": {{"engine.transform": {{}}}},
            "scripts": [{{"class": "Probe", "enabled": true, "values": {{}}}}]}}]}}"#
        );
        fs::write(assets.join(path), scene).unwrap();
    }

    let mut scene = Scene::new(Arc::new(engine_components()));
    scene.world_mut().insert_resource(Time::default());
    let library = Assets::new(AssetLibrary::open(assets));
    scene.world_mut().insert_resource(library);
    let mut game = Game::new(Schedule::default(), false);
    let mut settings = GameSettings::default();
    settings.player.version = "3.2.1".to_owned();
    settings.scenes = ["First.scene", "Levels/Second.scene"]
        .map(|path| BuildScene {
            path: path.to_owned(),
            enabled: true,
        })
        .into();
    game.set_settings(&mut scene, settings);
    let registry = scene.registry().clone();
    game.scripting.open_project(&root, &registry);
    game.scripting.compile_changes();
    while game.scripting.status() == ScriptStatus::Compiling {
        thread::sleep(Duration::from_millis(20));
        game.scripting.poll(Instant::now());
    }
    assert_eq!(game.scripting.status(), ScriptStatus::Ready);

    let path = game.scene_path(&scene, 0).unwrap();
    scene.load(&SceneFile::read(&path).unwrap());
    game.start(&mut scene, Some(&path));
    let mut run = |scene: &mut Scene| game.run_frame(scene, 0.02);
    assert_eq!(run(&mut scene), FrameOutcome::default());
    assert_eq!(position(&scene), [1.0, 0.0, 1.0]);
    assert!(run(&mut scene).has_changed_scene);
    assert_eq!(position(&scene), [0.0; 3]);
    assert_eq!(run(&mut scene), FrameOutcome::default());
    // Static fields are kept, and the old script was told about its end.
    assert_eq!(position(&scene), [2.0, 1.0, 1.0]);
    let last = run(&mut scene);
    assert!(last.wants_to_quit && !last.has_changed_scene);
    game.stop(&mut scene);
}
