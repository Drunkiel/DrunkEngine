using System;
using System.IO;
using Engine.Internal;

namespace Engine;

/// <summary>The running game.</summary>
public static class Application
{
    public static string companyName => Native.CompanyName;
    public static string productName => Native.ProductName;
    public static string version => Native.Version;

    /// <summary>Whether the game runs in the editor. False in a finished game.</summary>
    public static bool isEditor => Native.IsEditor;

    /// <summary>A folder for files that the game keeps, such as saved games. It is in the
    /// folder of the user, separately for every game, and may not exist yet.</summary>
    public static string persistentDataPath
    {
        get
        {
            string folder = Environment.GetFolderPath(
                Environment.SpecialFolder.ApplicationData, Environment.SpecialFolderOption.DoNotVerify);
            return Path.Combine(folder, Folder(companyName), Folder(productName));
        }
    }

    /// <summary>Ends the game after this frame. In the editor this is the same as Stop.</summary>
    public static void Quit() => Native.Quit();

    /// <summary>Names can contain characters that folders cannot have.</summary>
    private static string Folder(string name)
    {
        string cleaned = string.Join("_", name.Split([.. Path.GetInvalidFileNameChars(), '/', '\\', ':'])).Trim(' ', '.');
        return cleaned.Length > 0 ? cleaned : "Unnamed";
    }
}
