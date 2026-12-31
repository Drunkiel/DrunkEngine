use std::{path::Path, process::Command, thread};

use engine_build::{BuildProgress, BuildRequest, BuildTask, BuiltGame};

/// The game that is being built, and how the last build ended.
#[derive(Default)]
pub struct GameBuild {
    task: Option<BuildTask>,
    /// The user wants a build, but the scripts are still being compiled. Whether to run it.
    waiting: Option<bool>,
    run_after: bool,
    last: Option<Result<BuiltGame, String>>,
}

impl GameBuild {
    /// `None` if nothing is being built.
    pub fn progress(&self) -> Option<BuildProgress> {
        if self.waiting.is_some() {
            return Some(BuildProgress {
                text: "Checking the scripts".to_owned(),
                fraction: 0.0,
            });
        }
        self.task.as_ref().map(BuildTask::progress)
    }

    /// `None` before the first build of a project.
    pub fn last(&self) -> Option<&Result<BuiltGame, String>> {
        self.last.as_ref()
    }

    pub(crate) fn is_running(&self) -> bool {
        self.waiting.is_some() || self.task.is_some()
    }

    pub(crate) fn wait_for_scripts(&mut self, run: bool) {
        self.last = None;
        self.waiting = Some(run);
    }

    pub(crate) fn is_waiting(&self) -> bool {
        self.waiting.is_some()
    }

    pub(crate) fn start(&mut self, request: BuildRequest) {
        self.run_after = self.waiting.take().unwrap_or(false);
        self.task = Some(BuildTask::start(request));
    }

    pub(crate) fn fail(&mut self, error: String) {
        log::error!("could not build the game: {error}");
        self.waiting = None;
        self.last = Some(Err(error));
    }

    pub(crate) fn cancel(&mut self) {
        self.waiting = None;
        if let Some(task) = &self.task {
            task.cancel();
        }
    }

    /// Forgets everything, because another project is opened.
    pub(crate) fn clear(&mut self) {
        self.cancel();
        *self = Self::default();
    }

    /// Notices the end of a build.
    pub(crate) fn poll(&mut self) {
        let Some(result) = self.task.as_ref().and_then(BuildTask::result) else {
            return;
        };
        self.task = None;
        match result {
            Ok(game) => {
                let seconds = game.time.as_secs_f32();
                log::info!("built {} in {seconds:.0} s", game.program.display());
                if self.run_after {
                    run(&game.program);
                }
                self.last = Some(Ok(game));
            }
            Err(error) => self.fail(error),
        }
    }
}

/// Starts a game that was built.
fn run(program: &Path) {
    let mut command = Command::new(program);
    if let Some(folder) = program.parent() {
        command.current_dir(folder);
    }
    match command.spawn() {
        Ok(mut process) => {
            // Waiting releases the process once it has ended.
            thread::spawn(move || process.wait());
        }
        Err(error) => log::error!("could not start {}: {error}", program.display()),
    }
}
