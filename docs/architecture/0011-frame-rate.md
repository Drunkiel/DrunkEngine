# 11. Frame rate

## Decision

- The frame rate is the number of times per second that the game was advanced and
  drawn. `SceneEditor` records the time between two updates in
  `engine_core::FrameRate`. Pauses and single steps are not recorded.
- Only one OS window advances the game, and the others only draw. Without this rule,
  two open windows would count every frame twice. If that window is closed or
  minimized, another one takes over after a quarter of a second.
- The renderer waits until the previous frame of a window is finished before it
  starts a new one, so the measured time includes the work of the GPU.
- The average covers the time since Play or the last Reset. "1% low" is the frame rate of
  the slowest hundredth of the frames of the last ten seconds, and the worst frame is
  from the same time. The large number is the average of the last half second.
- "Vertical Sync" and "Frame Rate Limit" of the project apply only while the game is
  playing. At other times the editor always waits for the screen.
- Without V-Sync the swapchain uses `IMMEDIATE`, or `MAILBOX` if the driver does
  not have it. If there is neither, V-Sync stays on.

## Measuring a scene

Use `cargo run --release`, turn off V-Sync in Frame Stats, set no limit, and hide the
Scene window. Press Reset once the scene has loaded. The editor itself takes part of
every frame, so a game without it would be somewhat faster.
