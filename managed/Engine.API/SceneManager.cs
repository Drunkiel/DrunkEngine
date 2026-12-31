using System;
using System.IO;
using Engine.Internal;

namespace Engine;

/// <summary>A scene of the game.</summary>
/// <param name="path">Below the `Assets` folder. Empty if the scene was never saved.</param>
/// <param name="buildIndex">The place in the list of Build Settings, or -1.</param>
public readonly record struct Scene(string path, int buildIndex)
{
    public string name => Path.GetFileNameWithoutExtension(path);
}

/// <summary>Opens the scenes that are in the list of Build Settings.</summary>
public static class SceneManager
{
    /// <summary>The number of scenes in the list, without those that are turned off.</summary>
    public static int sceneCountInBuildSettings => Native.SceneCount;

    public static Scene GetActiveScene() => new(Native.GetScenePath(-1), Native.ActiveScene);

    /// <summary>Opens a scene after this frame, in place of the open one. All objects are
    /// destroyed. Static fields keep their values.</summary>
    /// <param name="name">Its name, or its path below `Assets` with or without extension.</param>
    public static void LoadScene(string name)
    {
        int count = Native.SceneCount;
        for (int i = 0; i < count; i++)
        {
            string path = Native.GetScenePath(i);
            string shortPath = Path.ChangeExtension(path, null);
            if (name == path || name == shortPath || name == Path.GetFileName(shortPath))
            {
                Native.LoadScene(i);
                return;
            }
        }
        Debug.LogError($"The scene `{name}` cannot be opened. Add it to the list in File, Build Settings.");
    }

    /// <param name="buildIndex">The place in the list, from 0.</param>
    public static void LoadScene(int buildIndex)
    {
        if (!Native.LoadScene(buildIndex))
        {
            Debug.LogError($"There is no scene with the number {buildIndex} in File, Build Settings.");
        }
    }
}
