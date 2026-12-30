using Engine;

public class AudioProbe : MonoBehaviour
{
    public AudioClip clip;
    public string results = "";

    private AudioSource source;

    void Start()
    {
        source = gameObject.AddComponent<AudioSource>();
        source.playOnAwake = false;
        Check(Resources.Load<AudioClip>("Coin") == clip && clip.name == "Coin", "clip");
        Check(Mathf.Abs(clip.length - 0.35f) < 0.01f && clip.channels == 1 && clip.frequency == 44100, "contents");
        Check(!source.isPlaying, "silent");
        source.clip = clip;
        source.loop = true;
        source.Play();
        source.time = 0.1f;
        Check(source.isPlaying && Mathf.Abs(source.time - 0.1f) < 0.01f, "playing");
        source.Pause();
        Check(!source.isPlaying, "paused");
        source.UnPause();
        Check(source.isPlaying && source.loop, "goes on");
        source.Stop();
        Check(!source.isPlaying, "stopped");
        source.PlayOneShot(clip, 0.5f);
        Check(source.isPlaying, "one shot");
        AudioSource.PlayClipAtPoint(clip, Vector3.up);
        Check(GameObject.Find("One shot audio") != null, "at point");
        AudioListener.volume = 0.5f;
        AudioListener.pause = true;
        Check(AudioListener.volume == 0.5f && AudioListener.pause, "listener");
        source.output = "Music";
        AudioMixer.SetVolume("Music", -6f);
        AudioMixer.SetMute("Effects", true);
        AudioMixer.SetVolume("Nothing", 1f);
        Check(AudioMixer.GetVolume("Music") == -6f && AudioMixer.GetVolume("Master") == 0f, "mixer volume");
        Check(AudioMixer.GetMute("Effects") && source.output == "Music", "mixer");
        results += "done";
    }

    private void Check(bool isRight, string what)
    {
        if (!isRight)
        {
            results += "wrong: " + what + ";";
        }
    }
}
