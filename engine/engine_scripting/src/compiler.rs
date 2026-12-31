//! Compiles the scripts of a project with the .NET SDK.

use std::{
    fs, io,
    path::{Path, PathBuf},
    time::SystemTime,
};

use engine_scene::ComponentRegistry;

use crate::{
    bindings, dotnet,
    input_class::{self, InputAsset},
    managed,
};

const PROJECT_FILE: &str = "Scripts.csproj";
const ASSETS_FOLDER: &str = "Assets";
/// Everything in it can be created again, so it does not belong in version
/// control.
const LIBRARY_FOLDER: &str = "Library";

/// The files of a project that have to do with scripts.
#[derive(Clone, Debug)]
pub struct ScriptProject {
    root: PathBuf,
}

/// A source file as of its last change.
pub type SourceFile = (PathBuf, SystemTime, u64);

#[derive(Debug)]
pub struct BuildResult {
    pub success: bool,
    pub messages: Vec<BuildMessage>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuildMessage {
    pub is_error: bool,
    pub text: String,
}

impl ScriptProject {
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.to_owned(),
        }
    }

    /// The C# part of the engine.
    pub fn engine_folder(&self) -> PathBuf {
        self.root.join(LIBRARY_FOLDER).join("Engine")
    }

    /// The compiled scripts.
    pub fn assembly(&self) -> PathBuf {
        self.root.join(LIBRARY_FOLDER).join("Scripts/Scripts.dll")
    }

    /// All scripts in the project, sorted.
    pub fn sources(&self) -> Vec<SourceFile> {
        let mut files = Vec::new();
        collect_sources(&self.root.join(ASSETS_FOLDER), &mut files);
        files.sort();
        files
    }

    /// Writes what is needed to compile the scripts, here or in an IDE.
    pub fn write_files(
        &self,
        registry: &ComponentRegistry,
        input: &[InputAsset],
    ) -> io::Result<()> {
        for (name, content) in managed::FILES {
            write_if_different(&self.engine_folder().join(name), content)?;
        }
        write_if_different(
            &self
                .root
                .join(LIBRARY_FOLDER)
                .join("Generated/Components.cs"),
            bindings::generate(registry).as_bytes(),
        )?;
        let sources: Vec<_> = self
            .sources()
            .iter()
            .filter_map(|(path, ..)| fs::read_to_string(path).ok())
            .collect();
        let is_used = |name: &str| {
            let mut sources = sources.iter();
            sources.any(|source| input_class::declares_class(source, name))
        };
        write_if_different(
            &self
                .root
                .join(LIBRARY_FOLDER)
                .join("Generated/InputActions.cs"),
            input_class::generate(input, is_used).as_bytes(),
        )?;
        write_if_different(&self.root.join(PROJECT_FILE), project_file().as_bytes())?;
        let ignore = self.root.join(".gitignore");
        if !ignore.exists() {
            fs::write(ignore, format!("/{LIBRARY_FOLDER}/\n"))?;
        }
        Ok(())
    }

    /// Takes seconds, so it should not run on the main thread.
    pub fn build(&self) -> Result<BuildResult, String> {
        self.run_build(&[])
    }

    /// Compiles the scripts for a finished game to a folder. [`write_files`](Self::write_files)
    /// must have run before. Does not disturb the editor, which may compile at the same time.
    pub fn build_game(&self, output: &Path, development: bool) -> Result<BuildResult, String> {
        // MSBuild needs the slashes at the end.
        let folder = |path: &Path| format!("{}/", path.display());
        let objects = self.root.join(LIBRARY_FOLDER).join("GameBuild/obj");
        let configuration = if development { "Debug" } else { "Release" };
        self.run_build(&[
            format!("-p:Configuration={configuration}"),
            format!("-p:OutputPath={}", folder(output)),
            format!("-p:BaseIntermediateOutputPath={}", folder(&objects)),
        ])
    }

    fn run_build(&self, arguments: &[String]) -> Result<BuildResult, String> {
        let dotnet = dotnet::find_root().ok_or("the .NET SDK was not found")?;
        let output = dotnet::command(&dotnet)
            .arg("build")
            .arg(self.root.join(PROJECT_FILE))
            .args(arguments)
            .args(["--nologo", "-v:quiet", "-clp:NoSummary"])
            .current_dir(&self.root)
            .output()
            .map_err(|error| format!("could not run dotnet: {error}"))?;
        let text = String::from_utf8_lossy(&output.stdout);
        let mut messages: Vec<BuildMessage> = Vec::new();
        for message in text.lines().filter_map(|line| self.parse_message(line)) {
            if !messages.contains(&message) {
                messages.push(message);
            }
        }
        let success = output.status.success();
        if !success && !messages.iter().any(|message| message.is_error) {
            let details = String::from_utf8_lossy(&output.stderr);
            let status = output.status;
            return Err(format!(
                "dotnet has failed ({status})\n{}\n{}",
                text.trim(),
                details.trim()
            ));
        }
        Ok(BuildResult { success, messages })
    }

    /// Shortens `/project/Assets/A.cs(1,2): error CS1002: ; expected [Scripts.csproj]`.
    fn parse_message(&self, line: &str) -> Option<BuildMessage> {
        let line = line.trim();
        let (place, text, is_error) = match line.split_once(": error ") {
            Some((place, text)) => (place, text, true),
            None => {
                let (place, text) = line.split_once(": warning ")?;
                (place, text, false)
            }
        };
        // The last part is the project file.
        let text = text.rsplit_once(" [").map_or(text, |(text, _)| text);
        let root = format!("{}{}", self.root.display(), std::path::MAIN_SEPARATOR);
        let place = place.strip_prefix(&root).unwrap_or(place);
        Some(BuildMessage {
            is_error,
            text: format!("{place}: {text}"),
        })
    }
}

/// Copies the C# part of the engine to a finished game.
pub fn write_engine_files(folder: &Path, development: bool) -> io::Result<()> {
    for (name, content) in managed::FILES {
        let is_needed = development || !(name.ends_with(".pdb") || name.ends_with(".xml"));
        if is_needed {
            write_if_different(&folder.join(name), content)?;
        }
    }
    Ok(())
}

/// The files of the installed .NET that a finished game needs, and their paths in a folder that
/// [`Scripting::open_compiled`](crate::Scripting::open_compiled) can use.
pub fn dotnet_files() -> Result<Vec<(PathBuf, PathBuf)>, String> {
    const FRAMEWORK: &str = "shared/Microsoft.NETCore.App";
    let root = dotnet::find_root().ok_or("the .NET SDK was not found")?;
    let major = managed::TARGET_FRAMEWORK.trim_start_matches("net");
    let major = major.split('.').next().unwrap_or_default();
    let mut files = Vec::new();
    for folder in ["host/fxr", FRAMEWORK] {
        let version = dotnet::newest(&root.join(folder), &format!("{major}."));
        let version = version.ok_or_else(|| {
            format!(
                "{} has no version {major} of .NET",
                root.join(folder).display()
            )
        })?;
        let entries = fs::read_dir(&version).map_err(|error| error.to_string())?;
        for entry in entries.flatten().filter(|entry| entry.path().is_file()) {
            let path = entry.path();
            let name = path.strip_prefix(&root).unwrap_or(&path).to_owned();
            files.push((path, name));
        }
    }
    for name in ["LICENSE.txt", "ThirdPartyNotices.txt"] {
        let path = root.join(name);
        if path.is_file() {
            files.push((path, name.into()));
        }
    }
    Ok(files)
}

fn collect_sources(folder: &Path, files: &mut Vec<SourceFile>) {
    // Files may disappear at any time; what cannot be read does not count.
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if metadata.is_dir() {
            collect_sources(&path, files);
        } else if path.extension().is_some_and(|extension| extension == "cs")
            && let Ok(modified) = metadata.modified()
        {
            files.push((path, modified, metadata.len()));
        }
    }
}

/// Keeps the time of unchanged files, so that they are not compiled again.
fn write_if_different(path: &Path, content: &[u8]) -> io::Result<()> {
    if fs::read(path).is_ok_and(|old| old == content) {
        return Ok(());
    }
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::write(path, content)
}

fn project_file() -> String {
    format!(
        r#"<!-- Generated by the editor. Changes are lost. -->
<Project>
  <PropertyGroup>
    <BaseIntermediateOutputPath>{LIBRARY_FOLDER}/obj/</BaseIntermediateOutputPath>
  </PropertyGroup>
  <Import Project="Sdk.props" Sdk="Microsoft.NET.Sdk" />
  <PropertyGroup>
    <TargetFramework>{framework}</TargetFramework>
    <AssemblyName>Scripts</AssemblyName>
    <RootNamespace />
    <OutputPath>{LIBRARY_FOLDER}/Scripts/</OutputPath>
    <AppendTargetFrameworkToOutputPath>false</AppendTargetFrameworkToOutputPath>
    <EnableDefaultItems>false</EnableDefaultItems>
    <Nullable>disable</Nullable>
    <ImplicitUsings>disable</ImplicitUsings>
    <GenerateDependencyFile>false</GenerateDependencyFile>
    <NuGetAudit>false</NuGetAudit>
    <!-- Fields that only the Inspector sets look unused. -->
    <NoWarn>$(NoWarn);CS0169;CS0414;CS0649</NoWarn>
  </PropertyGroup>
  <ItemGroup>
    <Compile Include="{ASSETS_FOLDER}/**/*.cs" />
    <Compile Include="{LIBRARY_FOLDER}/Generated/*.cs" />
    <Reference Include="Engine.API">
      <HintPath>{LIBRARY_FOLDER}/Engine/Engine.API.dll</HintPath>
      <Private>false</Private>
    </Reference>
  </ItemGroup>
  <Import Project="Sdk.targets" Sdk="Microsoft.NET.Sdk" />
</Project>
"#,
        framework = managed::TARGET_FRAMEWORK
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_shortened() {
        let project = ScriptProject::new(Path::new("/games/My Game"));
        let line = "/games/My Game/Assets/Player.cs(7,9): error CS1002: ; expected [/games/My Game/Scripts.csproj]";
        assert_eq!(
            project.parse_message(line),
            Some(BuildMessage {
                is_error: true,
                text: "Assets/Player.cs(7,9): CS1002: ; expected".to_owned(),
            })
        );
        assert_eq!(project.parse_message("Build started"), None);
    }
}
