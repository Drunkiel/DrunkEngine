//! Compiles the shaders, so that no external tools are needed.

use std::{env, error::Error, fs, path::Path};

use naga::{
    back::spv,
    front::wgsl,
    valid::{Capabilities, ValidationFlags, Validator},
};

const SHADER: &str = "shaders/scene.wgsl";

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo::rerun-if-changed={SHADER}");
    let source = fs::read_to_string(SHADER)?;
    let module =
        wgsl::parse_str(&source).map_err(|e| e.emit_to_string_with_path(&source, SHADER))?;
    let info = Validator::new(ValidationFlags::all(), Capabilities::empty())
        .validate(&module)
        .map_err(|e| e.emit_to_string_with_path(&source, SHADER))?;
    // The default options flip the Y axis, so Y points up in clip space.
    let words = spv::write_vec(&module, &info, &spv::Options::default(), None)?;
    let bytes: Vec<u8> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
    fs::write(Path::new(&env::var("OUT_DIR")?).join("scene.spv"), bytes)?;
    Ok(())
}
