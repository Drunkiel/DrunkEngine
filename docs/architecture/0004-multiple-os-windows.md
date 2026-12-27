# 4. Editor windows outside the main window

## Decision

- Each OS window is a *host* with its own docking layout. `WindowManager` owns
  all hosts; `editor_app` creates and closes OS windows to match them.
- A tab becomes a detached host when it is dropped outside its OS window, dropped
  as a floating panel, or moved with "Move to New Window". There are no panels
  floating inside the editor any more.
- The `EditorWindow` object moves between hosts, so tools keep their state. State
  that egui keeps itself, such as scroll positions, starts over.
- A host disappears with its last tab. Closing its OS window closes its tabs.
  Closing the main window exits the editor.
- `Placement::Floating` opens a window as a detached host.

## Moving a window back

"Dock to Main Window" in the context menu of the tab. Dragging a tab into another
OS window is not supported: on Wayland a program does not know where its windows
are. For the same reason the compositor chooses where a new window appears there;
on X11 it appears under the pointer.

## Drawing

- Every OS window has its own egui context, `Renderer`, swapchain and textures.
  All renderers share one Vulkan device. The GPU chosen for the main window must
  be able to draw to the others.
- On Wayland, windows use MAILBOX presentation if available. With FIFO, presenting
  to a hidden window can block, which would freeze the whole editor. The
  compositor limits how often windows are redrawn.
- Each window is redrawn on its own. After a window has handled input, the others
  are redrawn too, because they may show what was changed.

## Not done yet

- Saving which windows are open and where.
