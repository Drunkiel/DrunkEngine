use std::{f32::consts::TAU, path::Path, sync::Arc};

use engine_project::sections::{Echo, MixerEffects, MixerGroup, MixerSettings, Reverb};
use engine_scene::{
    ComponentRegistry, Scene,
    assets::Assets,
    audio::{AUDIO_SOURCE, AudioClipReference, AudioRolloff, AudioSource},
    components::{Camera, Transform},
    engine_assets::{AssetLibrary, AudioClipAsset, AudioData},
    glam::{Mat4, Vec3, vec3},
};

use crate::{Audio, Mixer, SharedMixer, VoiceSettings, sources::settings};

const RATE: u32 = 1000;

fn clip(channels: usize, samples: Vec<i16>) -> Arc<AudioClipAsset> {
    let data = AudioData {
        channels,
        rate: RATE,
        samples,
    };
    Arc::new(AudioClipAsset::from_data(1, "Test", data))
}

fn mix(mixer: &mut Mixer, count: usize) -> Vec<[f32; 2]> {
    let mut output = vec![[0.0; 2]; count];
    mixer.mix(&mut output, RATE);
    output
}

#[test]
fn sounds_are_added_and_end() {
    let mut mixer = Mixer::default();
    let half = i16::MAX / 2 + 1;
    let voice = mixer.play(clip(1, vec![half; 10]), VoiceSettings::default());
    mixer.play(clip(2, [half / 2, 0].repeat(4)), VoiceSettings::default());
    let output = mix(&mut mixer, 12);
    assert_eq!(output[0], [0.75, 0.5]);
    assert_eq!(output[5], [0.5, 0.5]);
    assert_eq!(output[11], [0.0, 0.0]);
    assert!(!mixer.is_active(voice));
    mixer.remove_finished();
    assert!(!mixer.has_voices());
}

#[test]
fn pitch_looping_and_pause() {
    let mut mixer = Mixer::default();
    let ramp: Vec<i16> = (0..10).map(|index| index * 1000).collect();
    let settings = VoiceSettings {
        pitch: 2.0,
        looping: true,
        ..Default::default()
    };
    let voice = mixer.play(clip(1, ramp), settings);
    let output = mix(&mut mixer, 7);
    let at = |index: usize| (output[index][0] * 32.768).round();
    assert_eq!([at(1), at(4), at(5), at(6)], [2.0, 8.0, 0.0, 2.0]);
    let time = mixer.time(voice);
    mixer.is_paused = true;
    assert_eq!(mix(&mut mixer, 5)[4], [0.0; 2]);
    assert_eq!(mixer.time(voice), time);
}

#[test]
fn sounds_come_from_their_place() {
    let source = AudioSource {
        spatial_blend: 1.0,
        max_distance: 11.0,
        ..Default::default()
    };
    let ears = Some(Mat4::IDENTITY);
    let volume = |source: &AudioSource, place: Vec3| {
        settings(source, Mat4::from_translation(place), ears).volume
    };
    let [left, right] = volume(&source, vec3(4.0, 0.0, 0.0));
    assert!(
        (right - 0.25).abs() < 1e-5 && left < right / 2.0,
        "{left} {right}"
    );
    assert_eq!(volume(&source, Vec3::ZERO), [1.0; 2]);
    let linear = AudioSource {
        rolloff: AudioRolloff::Linear,
        ..source.clone()
    };
    assert_eq!(volume(&linear, vec3(0.0, 0.0, 20.0)), [0.0; 2]);
    // In 2D the place does not matter.
    let flat = AudioSource {
        spatial_blend: 0.0,
        stereo_pan: 1.0,
        ..source
    };
    assert_eq!(volume(&flat, vec3(-50.0, 0.0, 0.0)), [0.0, 1.0]);
}

#[test]
fn audio_sources_play_in_the_game() {
    let folder = std::env::temp_dir().join(format!("engine_audio_{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("Beep.wav");
    write_wav(&path, 0.5);
    let library = AssetLibrary::open(folder.clone());
    let clip = library.audio_at(&path).unwrap().clone();
    assert!((clip.data().unwrap().length() - 0.5).abs() < 0.001);

    let mut scene = Scene::new(Arc::new(ComponentRegistry::with_engine_components()));
    scene.world_mut().insert_resource(Assets::new(library));
    let camera = scene.create("Camera", None);
    scene.add_component(camera, "engine.camera");
    assert!(scene.component::<Camera>(camera).is_some());
    let object = scene.create("Radio", None);
    scene.add_component(object, AUDIO_SOURCE);
    scene.edit_component(object, |source: &mut AudioSource| {
        source.clip = AudioClipReference(clip.id);
        source.spatial_blend = 1.0;
    });
    scene.edit_component(object, |transform: &mut Transform| {
        transform.position = vec3(-3.0, 0.0, 0.0);
    });
    let mixer = SharedMixer::default();
    Audio::start(scene.world_mut(), mixer.clone(), 1.0, Default::default());
    let entity = scene.entity(object).unwrap();
    Audio::update(&mut scene);
    let is_playing = |scene: &Scene| scene.world().resource::<Audio>().is_playing(entity);
    assert!(is_playing(&scene));
    let loudest = |ear: usize| {
        let mut output = vec![[0.0; 2]; 400];
        mixer.lock().mix(&mut output, 8000);
        output
            .iter()
            .map(|sample| sample[ear].abs())
            .fold(0.0, f32::max)
    };
    assert!(loudest(0) > 2.0 * loudest(1));

    // It starts again when the object becomes active again, but not when it has ended.
    scene.set_active(object, false);
    Audio::update(&mut scene);
    assert!(!is_playing(&scene) && !mixer.lock().has_voices());
    scene.set_active(object, true);
    Audio::update(&mut scene);
    assert!(is_playing(&scene));
    mixer.lock().mix(&mut vec![[0.0; 2]; 8000], 8000);
    for _ in 0..2 {
        Audio::update(&mut scene);
        assert!(!is_playing(&scene));
    }
    Audio::stop(scene.world_mut());
    std::fs::remove_dir_all(folder).unwrap();
}

/// Writes a tone with one channel.
fn write_wav(path: &Path, seconds: f32) {
    const RATE: u32 = 8000;
    let count = (seconds * RATE as f32) as u32;
    let mut file = Vec::new();
    file.extend(b"RIFF");
    file.extend((36 + count * 2).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend(16_u32.to_le_bytes());
    file.extend([1_u16, 1].map(u16::to_le_bytes).concat());
    file.extend([RATE, RATE * 2].map(u32::to_le_bytes).concat());
    file.extend([2_u16, 16].map(u16::to_le_bytes).concat());
    file.extend(b"data");
    file.extend((count * 2).to_le_bytes());
    for index in 0..count {
        let sample = (index as f32 / RATE as f32 * 440.0 * TAU).sin() * 20_000.0;
        file.extend((sample as i16).to_le_bytes());
    }
    std::fs::write(path, file).unwrap();
}

/// A tone with a rate of 8000, and how strong it is after some groups.
fn strength(groups: &MixerSettings, group: &str, frequency: f32) -> f32 {
    const RATE: u32 = 8000;
    let samples = (0..RATE).map(|index| {
        let sample = (index as f32 / RATE as f32 * frequency * TAU).sin() * 0.25;
        (sample * 32768.0) as i16
    });
    let data = AudioData {
        channels: 1,
        rate: RATE,
        samples: samples.collect(),
    };
    let mut mixer = Mixer::default();
    mixer.set_groups(groups);
    let settings = VoiceSettings {
        group: mixer.group(group),
        ..Default::default()
    };
    mixer.play(
        Arc::new(AudioClipAsset::from_data(1, "Tone", data)),
        settings,
    );
    let mut output = vec![[0.0; 2]; 4000];
    // New volumes are reached at the end of the first part.
    mixer.mix(&mut output, RATE);
    output.fill([0.0; 2]);
    mixer.mix(&mut output, RATE);
    let late = &output[..3000];
    late.iter()
        .map(|sample| sample[0].abs())
        .fold(0.0, f32::max)
        / 0.25
}

#[test]
fn groups_change_volume_and_tones() {
    let mut groups = MixerSettings::default();
    groups.groups.push(MixerGroup {
        name: "Steps".to_owned(),
        parent: "Effects".to_owned(),
        ..Default::default()
    });
    let near = |a: f32, b: f32| (a - b).abs() < 0.03;
    assert!(near(strength(&groups, "Steps", 440.0), 1.0));
    groups.groups[2].volume = -6.02;
    groups.groups[3].volume = 6.02;
    assert!(near(strength(&groups, "Steps", 440.0), 1.0));
    assert!(near(strength(&groups, "Effects", 440.0), 0.5));
    assert!(near(strength(&groups, "Missing", 440.0), 1.0));

    // Solo is also for what goes into the group, and Mute for everything below.
    groups.groups[2].solo = true;
    assert!(near(strength(&groups, "Steps", 440.0), 1.0));
    assert_eq!(strength(&groups, "Music", 440.0), 0.0);
    groups.groups[2].mute = true;
    assert_eq!(strength(&groups, "Steps", 440.0), 0.0);

    let mut groups = MixerSettings::default();
    groups.groups[1].effects.low_pass = Some(500.0);
    assert!(near(strength(&groups, "Music", 50.0), 1.0));
    assert!(strength(&groups, "Music", 3000.0) < 0.05);
    groups.groups[1].effects.low_pass = None;
    groups.groups[1].effects.high_pass = Some(1000.0);
    assert!(near(strength(&groups, "Music", 3500.0), 1.0));
    assert!(strength(&groups, "Music", 100.0) < 0.05);
}

#[test]
fn echo_and_reverb_go_on_and_fade() {
    let click = |effects: MixerEffects| {
        let mut groups = MixerSettings::default();
        groups.groups[0].effects = effects;
        let mut mixer = Mixer::default();
        mixer.set_groups(&groups);
        mixer.play(clip(1, vec![16384]), VoiceSettings::default());
        mix(&mut mixer, 20_000)
    };
    let echo = Echo {
        delay: 0.1,
        decay: 0.5,
        amount: 1.0,
    };
    let output = click(MixerEffects {
        echo: Some(echo),
        ..Default::default()
    });
    let at = |index: usize| output[index][0];
    assert_eq!([at(0), at(50), at(100), at(200)], [0.5, 0.0, 0.5, 0.25]);

    let output = click(MixerEffects {
        reverb: Some(Reverb {
            size: 1.0,
            amount: 1.0,
        }),
        ..Default::default()
    });
    let loudest = |range: std::ops::Range<usize>| {
        let samples = output[range].iter().flatten();
        samples.fold(0.0_f32, |loudest, sample| loudest.max(sample.abs()))
    };
    let (early, late) = (loudest(1..500), loudest(19_000..20_000));
    assert!(
        early > 0.01 && early < 1.0 && late < early / 100.0,
        "{early} {late}"
    );
}
