using System;
using Engine.Internal;

namespace Engine;

/// <summary>A file with a sound. Two objects for the same file are equal.</summary>
public sealed class AudioClip : IEquatable<AudioClip>
{
    internal ulong Id { get; }

    internal AudioClip(ulong id) => Id = id;

    /// <summary>Empty if the file does not exist any more.</summary>
    public string name => Native.GetAssetName(AssetKind.AudioClip, new AssetPart(Id, 0));

    /// <summary>In seconds. Waits until the file is decoded.</summary>
    public float length => Native.Audio(AudioValue.Length, Id, null);

    public int channels => (int)Native.Audio(AudioValue.Channels, Id, null);

    /// <summary>Samples per second.</summary>
    public int frequency => (int)Native.Audio(AudioValue.Frequency, Id, null);

    public bool Equals(AudioClip? other) => other is not null && Id == other.Id;
    public override bool Equals(object? other) => Equals(other as AudioClip);
    public override int GetHashCode() => Id.GetHashCode();
    public override string ToString() => $"{name} (AudioClip)";
    public static bool operator ==(AudioClip? a, AudioClip? b) => a is null ? b is null : a.Equals(b);
    public static bool operator !=(AudioClip? a, AudioClip? b) => !(a == b);
}

/// <summary>The groups of the Audio Mixer. Changes last until the game stops.</summary>
/// <remarks>Groups are given by their name. Nothing happens if there is none with it.</remarks>
public static class AudioMixer
{
    /// <summary>In decibels, where 0 changes nothing and -80 is silence.</summary>
    public static float GetVolume(string group) => Native.Mixer(group, MixerValue.Volume, null);

    public static void SetVolume(string group, float decibels) =>
        Native.Mixer(group, MixerValue.Volume, decibels);

    public static bool GetMute(string group) => Native.Mixer(group, MixerValue.Mute, null) != 0f;

    public static void SetMute(string group, bool mute) => Native.Mixer(group, MixerValue.Mute, mute ? 1f : 0f);

    /// <summary>Removes tones above a frequency in Hz. 0 turns it off.</summary>
    public static void SetLowPass(string group, float frequency) =>
        Native.Mixer(group, MixerValue.LowPass, frequency);

    /// <summary>Removes tones below a frequency in Hz. 0 turns it off.</summary>
    public static void SetHighPass(string group, float frequency) =>
        Native.Mixer(group, MixerValue.HighPass, frequency);

    /// <summary>How loud the echo is, from 0 to 1.</summary>
    public static void SetEcho(string group, float amount) => Native.Mixer(group, MixerValue.Echo, amount);

    /// <summary>How loud the room is, from 0 to 1.</summary>
    public static void SetReverb(string group, float amount) => Native.Mixer(group, MixerValue.Reverb, amount);

    /// <summary>Decibels for a slider from 0 to 1.</summary>
    public static float ToDecibels(float volume) => volume <= 0.0001f ? -80f : 20f * Mathf.Log10(volume);
}
