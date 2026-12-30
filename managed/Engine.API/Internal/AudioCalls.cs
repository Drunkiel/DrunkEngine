namespace Engine.Internal;

/// <summary>What the generated class of the Audio Listener needs. Not for games.</summary>
public static class AudioCalls
{
    public static float Volume
    {
        get => Native.Audio(AudioValue.Volume, 0, null);
        set => Native.Audio(AudioValue.Volume, 0, value);
    }

    public static bool Pause
    {
        get => Native.Audio(AudioValue.Pause, 0, null) != 0f;
        set => Native.Audio(AudioValue.Pause, 0, value ? 1f : 0f);
    }
}
