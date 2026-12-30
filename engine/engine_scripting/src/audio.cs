
namespace Engine
{
    using Engine.Internal;

    public partial class AudioSource
    {
        public bool loop
        {
            get => looping;
            set => looping = value;
        }

        /// <summary>False while it is paused.</summary>
        public bool isPlaying => GetIsPlaying();

        /// <summary>Where the clip is, in seconds.</summary>
        public float time
        {
            get => GetTime();
            set => SetTime(value);
        }

        /// <summary>Plays another clip at the same time. Several can overlap.</summary>
        public void PlayOneShot(AudioClip clip) => PlayOneShot(clip, 1f);

        /// <summary>Plays a clip in 3D without an Audio Source in the scene.</summary>
        public static void PlayClipAtPoint(AudioClip clip, Vector3 position, float volume = 1f)
        {
            if (clip is null)
            {
                return;
            }
            var created = new GameObject("One shot audio");
            created.transform.position = position;
            AudioSource source = created.AddComponent<AudioSource>();
            source.clip = clip;
            source.volume = volume;
            source.spatialBlend = 1f;
            source.Play();
            Destroy(created, clip.length + 0.1f);
        }
    }

    public partial class AudioListener
    {
        /// <summary>The volume of the whole game, from 0 to 1.</summary>
        public static float volume
        {
            get => AudioCalls.Volume;
            set => AudioCalls.Volume = value;
        }

        /// <summary>Stops all sounds of the game where they are.</summary>
        public static bool pause
        {
            get => AudioCalls.Pause;
            set => AudioCalls.Pause = value;
        }
    }
}
