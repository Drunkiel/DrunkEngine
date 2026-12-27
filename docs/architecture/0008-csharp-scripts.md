# 8. C# scripts

## Decision

- .NET runs inside the process of the engine, started through `hostfxr`. The engine
  owns the scene; C# has thin objects that contain only an id.
- C# calls the engine through a table of functions, and the engine calls C# through
  another one. Both are exchanged once at the start. No library for this was added:
  the hosting functions are few, and `netcorehost` downloads files while building.
- The engine calls C# a few times per frame, not once per script. C# then runs all
  scripts itself.
- The API copies Unity, so that existing knowledge and examples can be used.

## Access to components

The editor writes a C# class for every registered component, from the same
information that the Inspector uses. Components of plugins are therefore available
without extra work. Reading or writing a field is one call into the engine.

Methods written in Rust have to be registered with a name, because reflection does
not know them. `Transform` is written by hand, because its properties depend on the
parents.

## Compiling

- The editor writes `Scripts.csproj` and runs `dotnet build` in the background when a
  file has changed. The same project file gives IDEs their information.
- Compiled files are in `Library`, which can be deleted at any time.
- Scripts are loaded in an `AssemblyLoadContext` that can be unloaded. They are
  loaded again on every Play, so static fields start with their initial values.
- Changes made while the game is running are compiled after it stops.
- The C# part of the engine is compiled by the build script of `engine_scripting`
  and embedded. Without the .NET SDK the engine builds, but cannot run scripts.

## Values in the Inspector

A scene stores only the fields that the user has changed. All others follow the code,
also when the code changes later. References are stored as the id of the object.

## Limits

- An endless loop or a stack overflow in a script stops the whole editor. Only a
  separate process could prevent that.
- One game per process, because .NET can be started only once.
- Scripts can use the scene only on the main thread.
- An object can have one script of each class.
