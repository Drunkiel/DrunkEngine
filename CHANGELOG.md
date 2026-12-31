# Changelog

## Unreleased

### Fixed

- Quick clicks are no longer lost in a game that draws slowly.
- An element that a script selects in `Awake` or `Start` stays selected.
- A `NullReferenceException` in a script ended the whole editor. It is now shown in the Console.
- "Open Animation Window" in the Inspector opens the selected clip, also if no object of the scene
  plays it. Before, the window stayed empty.
- A gamepad that was disconnected while no game was running filled the Console with errors.
- Gamepads that come back work again without opening the project again.
- Handles of scroll bars can be seen.
- Models without a mesh and with one object at the top, as in files that only contain animations,
  have an object around it. Before, their animations moved the whole character.

### Added

- Humanoids: characters play animations that were made for another skeleton, for example from
  Mixamo on a model from Blender or Unreal. Bones are found by their names, and the Avatar window
  shows and corrects them.
- Root motion: "Apply Root Motion" of the Animator moves the object or its Rigidbody with the steps
  of the animation, and `OnAnimatorMove` in C# replaces that.
- Inverse kinematics: the components Two Bone IK, Look At IK, Chain IK and Foot IK, and
  `OnAnimatorIK` in C#.
- State machines in state machines, in the Animator window and in `.controller` files.
- Scroll views with scrollbars, input fields and dropdowns, in GameObject, UI and in C#. Contents
  are moved with the mouse, the wheel, the right stick, and by the selection.
- A keyboard on the screen for players who choose an input field with a gamepad.
- Styles in texts with tags such as `<b>` and `<color=red>`, bold and italic text, "Best Fit",
  justified text, three dots for long texts, spacing of letters, and the effects Outline and Shadow.
- Fonts have a bold and italic font, and others for letters that they lack.
- Mask, which has the shape of an image, and soft edges of Rect Mask 2D.
- Navigation of user interfaces: chosen neighbors, from the last control to the first one, between
  canvases, and arrows in the Scene window.
- Canvas Scaler with Expand and Shrink, Aspect Ratio Fitter, Safe Area, and a choice of screens in
  the Game window.
- Finished games: File, Build Settings turns a project into a game that runs without the editor
  and without an installed .NET. All assets are in one file.
- Splash screen with your logo and that of the engine. Position, size, background, time and
  whether each of them is shown can be chosen, with a preview.
- `SceneManager` and `Application` in C#.
- `GamePlugin` for components and systems that finished games need. `EditorRegistrar` lost
  `register_component` and `schedule`; use `register_plugin`.
- The page Player of the project settings has an effect. This adds the dependency `libc`.
- Sounds in WAV, OGG, MP3 and FLAC files. The Inspector shows and plays them.
- Audio Source, which plays a sound everywhere or in 3D, and Audio Listener. "Master Volume",
  "Speaker Mode" and "Sample Rate" in the project settings have an effect. This adds the
  dependencies `symphonia` and `cpal`, which needs the ALSA library on Linux.
- `AudioSource`, `AudioListener` and `AudioClip` in C#.
- Audio Mixer: groups with a fader, Mute, Solo, Low Pass, High Pass, Echo and Reverb. "Output" of
  an Audio Source chooses the group, and `AudioMixer` in C# changes it while the game runs.
- Animations for 2D, 3D and user interfaces. Clips in `.anim` files change any number, color,
  switch, sprite or other value of components and scripts, with curves, and call methods of
  scripts. The Animation window edits them, with a preview and recording.
- Animator with controllers in `.controller` files: states, transitions with conditions,
  parameters, blend trees with one or two parameters, layers with weights and masks. The Animator
  window edits them and shows the state of the running game.
- Animations of glTF, GLB and FBX models, also from a file of their own for the same bones. The
  Inspector and the Animation window show them, and "Edit a Copy" makes a file to change.
- Several images dragged into the scene become an object with an animation.
- `Animator`, `AnimatorStateInfo` and `AnimationEvent` in C#.
- Several files and folders can be selected in the Project window with Ctrl, Shift, Ctrl+A or a
  frame, and be moved, deleted and dragged into the scene together.
- Presets in `.preset` files with the values of a component, a script or import settings. The
  page "Presets" in the project settings chooses those for new objects and files.
- `SettingsPage::with_scene` for pages that need the files of the project.
- Prefabs with instances, variants and prefabs in prefabs. They are edited in a view of their
  own, and changes in instances can be applied or reverted.
- `Prefab` in C#, with `Instantiate` and `Resources.Load<Prefab>`.
- "Message Details" shows all of a message after a double click in the Console, with its
  source and time. Messages that repeat are one row with a number.
- Models in the formats glTF, GLB, FBX, OBJ and STL, with hierarchy, materials, images and
  bones. They can be dragged into the scene. This adds the dependencies `gltf`, `base64` and
  `ufbx`, which needs a C compiler.
- Materials in `.mat` files, with the shaders Standard (metallic, smoothness, normal,
  occlusion and emission) and Unlit, cutout and transparent surfaces, and a preview.
- Skinned Mesh Renderer. The Scene window shows the bones of selected objects.
- Point and spot lights, shadows of the directional light, and a sky with light and
  reflections. "Shadows" and "Shadow Distance" are in the project settings.
- Mesh colliders for imported meshes, and "Convex".
- `Material`, `Mesh`, `Model`, `Texture`, `Renderer`, `Light` and all new components in C#.
- BMP, TGA and HDR images.
- Icons for windows, menus, objects, components and files. Their colour shows the kind.
- The Hierarchy has a search field and a button to create objects.
- `theme` has icons and ready-made parts for windows of plugins; `WindowDescriptor::icon`
  and `SettingsPage::with_icon`.
- 2D physics with `rapier2d`: Rigidbody 2D; box, circle and capsule colliders; triggers;
  `Physics2D` with raycasts and other queries, and messages such as `OnCollisionEnter2D` in
  C#. The page "Physics 2D" in the project settings has gravity and layers.
- "Static Sprite" and "Dynamic Sprite" in the menu "2D Object".
- Input actions in `.inputactions` files, with a window to edit them, action maps,
  composites, processors and the interactions Hold, Tap and Multi Tap.
- Gamepads. This adds the dependency `gilrs`, which needs `libudev` on Linux.
- Player Input component, `InputActionReference`, and a generated C# class for every file
  with actions.
- Players can choose their own keys. `PlayerPrefs` keeps them.
- Buttons, sliders and toggles react to the mouse, the keyboard and gamepads, and change
  their colors. Methods to call can be chosen in the Inspector.
- `IPointerClickHandler` and other interfaces for events of user interfaces.
- Event System component.
- `test_projects` with projects for testing by hand.
- PNG, JPG, TTF and OTF files are imported, with settings in `.meta` files.
- Sprite Editor: slicing automatically, by a grid or by hand, pivots, and borders for 9
  slices.
- Sprite Renderer with sorting layers, flipping, slicing and tiling. The menu "2D Object"
  has simple shapes.
- 2D view in the Scene window, and orthographic cameras.
- User interfaces: canvases on the screen and in the world, anchors, images, text, masks,
  layout groups, and the look of buttons, sliders and toggles.
- `Sprite`, `Font`, `Resources` and all new components in C#.
- Colors have an alpha channel. It counts only for sprites and user interfaces.
- F looks at the selection while the pointer is over the Scene window, without clicking it
  first.
- Several objects can be selected: in the Hierarchy with Ctrl, Shift and Ctrl+A, in the
  Scene window with Ctrl, Shift and a rectangle. Handles, dragging, deleting and
  duplicating work on all of them.
- The Inspector edits components and scripts of all selected objects at once.
- Copy and paste of objects, also between scenes.
- "Duplicate as Grid" in the Edit menu.
- Frame Stats shows the real frame rate of the game with average, 1% low, worst frame
  and a graph, and the number of objects and triangles.
- "Vertical Sync" and "Frame Rate Limit" in the project settings have an effect. The
  game was limited to 200 updates per second before.
- Physics with Rapier: Rigidbody; box, sphere, capsule and mesh colliders; triggers;
  fixed, hinge and spring joints. The Scene window shows their outlines.
- Physics in C#: forces, velocities, `OnCollisionEnter` and similar methods, raycasts and
  other queries.
- Layers of objects, a table of layers that collide, and `LayerMask`.
- References to other objects in components (`ObjectReference`).
- `ComponentBuilder::world_function` and `requires`; `ComponentRegistry::extend`.
- `SettingsPage::with_project` for pages that need several sections.
- Frame Stats shows the time of a physics step and the number of active objects.
- A benchmark with many moving objects.
- C# scripts with an API like that of Unity: `MonoBehaviour`, `GameObject`,
  `Transform`, `Input`, `Time`, coroutines, creating, destroying and finding objects.
- C# classes for all components, including those of plugins.
- `ComponentBuilder::function` makes methods of components available to scripts.
- "Create C# Script" in the Project window. Files that are not scenes open in the
  default program.
- Scripts in the Inspector, with references to objects.
- FixedUpdate, and keyboard and mouse input in the Game window.
- `WindowDescriptor::show_on_play`; the Game window comes to the front on Play.
- Scenes with objects and components, based on `bevy_ecs`, stored in `.scene`
  files.
- Scene, Game, Hierarchy, Inspector and Project windows.
- Handles for moving, rotating and scaling objects.
- GameObject menu with Empty, Cube, Sphere, Capsule, Cylinder, Plane, Quad,
  Directional Light and Camera.
- Undo and Redo. Play, Pause and Step.
- 3D rendering with colours and a directional light.
- `EditorRegistrar::register_component` and `EditorRegistrar::schedule`.
- `EditorContext::scene`, `scene_mut`, `show_scene`, `is_focused` and `send`.
- `WindowDescriptor::without_margin`.
- A question about unsaved changes before a scene is closed.
- Rotator component in the sample plugin.
- Tabs can be dragged out into OS windows of their own, and moved back with
  "Dock to Main Window".
- Projects: New, Open, Open Recent and Save in the File menu. The last project is
  opened at startup.
- Project Settings window in the Edit menu, with pages for Player, Time, Graphics,
  Physics, Input, Audio, and Tags and Layers. Extensions can add pages.
- `Placement::Floating` and `WindowDescriptor::menu`.
- `theme::property` and `theme::number_field`.
- Editor theme modelled on Unity 2022.3, with the Inter font.
- `EditorWindow::toolbar` for controls above the content of a window.
- Status bar with the latest log message.
- `LogBuffer::last` and `LogBuffer::count`.
- "Close Tab" in the context menu of tabs, and closing with the middle button.
- Documentation index, architecture overview, system registry, coding standards.

### Changed

- "Clean" in the Console is a button with text.
- The folders in the Project window are apart from the files.
- `SceneFile` reads and writes scene files; `SceneSnapshot` is only a copy in memory.
- Scene files have format 5. Older ones can be opened, but not with older versions of the
  engine once they are saved again.
- `MeshRenderer.mesh` is a `Mesh` in C# instead of an enum. `PrimitiveMesh.Cube` still works.
- Back sides of surfaces are not drawn, unless the material is double-sided.
- New scenes have a sky. Lights have shadows, also in older scenes.
- F also looks at the children of the selected objects.
- New look of the editor: separate rounded panels, more space, section headers in the
  Inspector, and menus and Play controls in one bar.
- The Inspector takes the whole height of the editor.
- Scene files store layers.
- New cubes, spheres and other shapes have a collider. Those in existing scenes do not;
  add one with "Add Component".
- The Physics settings and the layers are used.
- Development builds are optimized. The first build takes longer.
- Undo stores and restores only changed objects. The Hierarchy draws only visible rows,
  and the renderer only visible meshes.
- `Scripting::update` is divided into `begin_frame`, `fixed_update`, `send_collisions`
  and `update`.
- Scene files of older versions can still be opened.
- `EditorRegistrar::register_component` returns a `ComponentBuilder`.
- The Input settings are used by scripts.
- The .NET SDK is needed to build the engine with support for scripts.
- Projects have an `Assets` folder. A new project starts with
  `Assets/Scenes/Main.scene`.
- The Time settings are used while playing.
- Frame Stats and Notes are no longer open at startup.
- Numbers are shown without trailing zeros.
- `Editor::ui` takes the host to draw, and `Editor::open_default_windows` is now
  `Editor::start`.
- `Renderer::render` takes a function to call before presenting.
- Informational messages of winit are no longer logged.
- The Console shows icons, message counts and the source below each message.
- The Window menu marks open windows with a check mark.
- Tabs no longer have a close button.

## 0.1.0 – 2026-12-27

- Editor with dockable windows, extensions and a sample plugin.
- Console and Frame Stats windows.
- Vulkan renderer for the editor interface.
