//! Runs games written in C#.
//!
//! .NET runs inside the process of the engine. The engine keeps the scene; scripts
//! reach it through a table of functions, see `native`. The C# side is in the
//! `managed` folder of the repository.
//!
//! - [`Scripting`] is what the editor uses: it compiles the scripts of a project,
//!   and runs them.
//! - `bindings` writes a C# class for every registered component.
//! - `host` starts .NET, `runtime` calls it, and `native` is called by it.

mod bindings;
mod classes;
mod compiler;
mod dotnet;
mod host;
mod input;
mod native;
mod runtime;
mod scripting;

pub use classes::{FieldKind, ScriptClass, ScriptField};
pub use input::{GameInput, InputFrame, KeySet, key_number};
pub use scripting::{Frame, ScriptStatus, Scripting, script_template};

/// The compiled C# part of the engine.
mod managed {
    include!(concat!(env!("OUT_DIR"), "/managed.rs"));
}
