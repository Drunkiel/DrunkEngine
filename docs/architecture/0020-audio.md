# 0020: Sounds

Status: accepted

## Decision

- `symphonia` reads WAV, OGG (Vorbis), MP3 and FLAC, and `cpal` opens the device. The mixer is our
  own, because it is small, and has to follow the objects of the scene.
- Components are named as in Unity: `AudioSource` and `AudioListener`. Without a listener, the
  camera of the game hears the sounds, so that new scenes are not silent.
- `engine_assets` decodes a whole file in a thread when it is needed first. Samples stay in memory
  with 16 bits: a minute of stereo at 48 kHz needs 11 MB.
- `engine_audio` has three parts: `Mixer` adds voices and knows nothing about scenes, `Audio` starts
  and changes voices for the Audio Sources, and `AudioOutput` owns the device.
- The device takes samples in its own thread. The mixer is behind a lock that the game only holds
  for a moment. Nothing is allocated or freed while mixing.
- Changes of the volume are spread over the next samples, because jumps can be heard.

## 3D

The part given by "Spatial Blend" gets quieter with the distance, and one ear hears more of it.
Logarithmic is the minimum distance divided by the distance, and Linear reaches silence at the
maximum distance. Sounds with two channels become one in 3D.

## The mixer

- A project has one, in `ProjectSettings/audio_mixer.json`, and not files as in Unity. Most games
  need one, and scripts find a group by its name without a reference.
- Groups are a list. A group can only go into one above it, so there are no circles, and one way
  through the list from the end mixes all of them. The first one, Master, goes to the speakers.
- Each group applies Low Pass, High Pass, Echo and Reverb in this order, and then its volume.
- What scripts change is kept beside the settings and is gone when the game stops.
- Sounds in the Inspector do not go through the mixer.

## The device

- It is opened with the first sound, and again if it was disconnected.
- Without a device there is one warning. Sounds still end after their time, so games behave the
  same.
- If the device does not support the sample rate of the project, its usual one is used.

## Limits

- No Doppler or recording. Long music is not streamed from the file.
- Only the two speakers in front are used.
- The mixer has no snapshots, sends or ducking. Audio Sources keep the name of their group, so
  renaming a group does not change them. A name without a group means the first group.
