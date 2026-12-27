//! Compiles the C# part of the engine, which is in the `managed` folder of the
//! repository, and embeds it in the crate.
//!
//! Without the .NET SDK the engine still builds, but cannot run scripts.

use std::{
    env,
    error::Error,
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
};

#[path = "src/dotnet.rs"]
mod dotnet;

/// The files that games and the runtime need.
const FILES: [&str; 6] = [
    "Engine.API.dll",
    "Engine.API.pdb",
    "Engine.API.xml",
    "Engine.Managed.dll",
    "Engine.Managed.deps.json",
    "Engine.Managed.runtimeconfig.json",
];

fn main() -> Result<(), Box<dyn Error>> {
    let root = Path::new(&env::var("CARGO_MANIFEST_DIR")?).join("../../managed");
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=src/dotnet.rs");
    println!("cargo::rerun-if-changed={}", root.display());
    println!("cargo::rerun-if-env-changed=DOTNET_ROOT");

    let output = PathBuf::from(env::var("OUT_DIR")?);
    let mut code = String::new();
    match build(&root, &output) {
        Ok(framework) => {
            writeln!(code, "pub const TARGET_FRAMEWORK: &str = {framework:?};")?;
            writeln!(code, "pub const FILES: &[(&str, &[u8])] = &[")?;
            for file in FILES {
                let path = output.join("managed").join(file);
                writeln!(code, "    ({file:?}, include_bytes!({path:?})),")?;
            }
            writeln!(code, "];")?;
        }
        Err(BuildError::NoSdk) => {
            println!(
                "cargo::warning=the .NET SDK was not found; the engine will not run C# scripts"
            );
            // A file that never exists makes cargo try again next time.
            println!("cargo::rerun-if-changed=.NET SDK");
            writeln!(code, "pub const TARGET_FRAMEWORK: &str = \"\";")?;
            writeln!(code, "pub const FILES: &[(&str, &[u8])] = &[];")?;
        }
        Err(BuildError::Failed(message)) => return Err(message.into()),
    }
    fs::write(output.join("managed.rs"), code)?;
    Ok(())
}

enum BuildError {
    NoSdk,
    Failed(String),
}

/// Returns the version of .NET that was built for, e.g. `net11.0`.
fn build(root: &Path, output: &Path) -> Result<String, BuildError> {
    let dotnet = dotnet::find_root().ok_or(BuildError::NoSdk)?;
    let version = dotnet::command(&dotnet)
        .arg("--version")
        .current_dir(root)
        .output()
        .ok()
        .filter(|version| version.status.success())
        .ok_or(BuildError::NoSdk)?;
    let version = String::from_utf8_lossy(&version.stdout);
    let major = version.split('.').next().unwrap_or_default().trim();
    let framework = format!("net{major}.0");

    let result = dotnet::command(&dotnet)
        .arg("build")
        .arg(root.join("Engine.Managed/Engine.Managed.csproj"))
        .args(["--nologo", "-v:quiet", "-c", "Release"])
        .arg("-o")
        .arg(output.join("managed"))
        .arg(format!("-p:EngineTargetFramework={framework}"))
        .arg(format!(
            "-p:EngineObjPath={}",
            output.join("managed_obj").display()
        ))
        .output()
        .map_err(|error| BuildError::Failed(format!("could not run dotnet: {error}")))?;
    if result.status.success() {
        Ok(framework)
    } else {
        Err(BuildError::Failed(format!(
            "the C# part of the engine does not compile:\n{}",
            String::from_utf8_lossy(&result.stdout)
        )))
    }
}
