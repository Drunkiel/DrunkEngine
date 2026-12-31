# 0021: Building games

Status: accepted

## Decision

- `engine_game` runs a game: the order of a frame, starting and stopping, changing scenes, input
  and the splash screen. The editor uses the same code for Play, so that a game behaves the same
  in both.
- `game_player` is the program of every finished game. It opens a window and reads the files next
  to it. It is compiled by cargo from the source of the engine when a game is built, so that it
  always belongs to the same version. An editor without the source uses a `game_player` next to
  its own program.
- `engine_build` puts the game together in a thread and replaces the old one only at the end:

```text
Builds/Linux/
├── My Game                    game_player under another name
└── My Game_Data/
    ├── game.pack              scenes, assets and settings in one file
    ├── Managed/               the compiled scripts and the C# part of the engine
    └── DotNet/                the .NET runtime, if it is included
```

- It never deletes a folder that has no `game.pack`, so a wrong output folder does no harm.

## The pack

`engine_project::storage` reads files either from folders or from a mounted pack. Paths stay the
same, so nothing that reads assets has to know about packs. Files are not compressed or encrypted:
images and sounds are compressed already, and a key inside of the game would protect nothing.

All assets are included, because `Resources.Load` finds them by name. Scenes only are if they are
in the list of Build Settings. Scripts, presets and files of other programs such as `.blend` are
left out.

## .NET

Copying the runtime (about 80 MB) means that players need not install anything. Without it, the
player looks for an installed one, like the editor. On Linux, .NET needs the library ICU, which
nearly all desktop systems have.

.NET turns reading from address 0 into a `NullReferenceException` with a signal. The signal stack
that Rust makes for its main thread was too small for that and ended the process, so `host.rs`
releases it before .NET starts.

## Changing scenes

`SceneManager.LoadScene` works after the frame, as in Unity. Scripts get `OnDisable` and
`OnDestroy`, then physics, animations and sounds start again with the new objects. Static fields,
the volume and changes in the Audio Mixer stay. In the editor, Stop brings the first scene back.

## The splash screen

It is drawn while the assets are read in a thread. The first scene is opened while the logos do
not move, and drawn behind them until its images are on the graphics card. So the time in the
settings is the shortest one. The logo of the game is stored apart from the assets, because it is
needed before them. Both logos can be moved, changed in size and turned off.

## Plugins

Components and systems in Rust belong in a `GamePlugin`, which knows nothing about the editor. An
`EditorExtension` adds it with `register_plugin`. `editor_app` and `game_player` each have a list.

## Limits

- Games are built for the system of the editor. Everything is written to work on Windows too, but
  this was not tried. Building for another system needs its compiler and its .NET.
- A game for Linux needs a system with a `glibc` that is not older than that of the computer it
  was built on, and the libraries for sounds and gamepads.
- There is no `DontDestroyOnLoad`, no loading in the background and no several scenes at once.
- The program has no icon of its own.
