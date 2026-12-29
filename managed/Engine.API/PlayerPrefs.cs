using System;
using System.Collections.Generic;
using System.IO;
using System.Text.Json;
using Engine.Internal;

namespace Engine;

/// <summary>Small values that are kept when the game ends, such as settings. They are in the
/// folder of the user, separately for every game.</summary>
public static class PlayerPrefs
{
    private static Dictionary<string, JsonElement>? values;
    private static bool isChanged;

    private static Dictionary<string, JsonElement> Values => values ??= Read();

    public static bool HasKey(string key) => Values.ContainsKey(key);

    public static string GetString(string key, string defaultValue = "") =>
        Values.TryGetValue(key, out JsonElement value) && value.ValueKind == JsonValueKind.String
            ? value.GetString()!
            : defaultValue;

    public static int GetInt(string key, int defaultValue = 0) =>
        Values.TryGetValue(key, out JsonElement value) && value.ValueKind == JsonValueKind.Number && value.TryGetInt32(out int number)
            ? number
            : defaultValue;

    public static float GetFloat(string key, float defaultValue = 0f) =>
        Values.TryGetValue(key, out JsonElement value) && value.ValueKind == JsonValueKind.Number
            ? value.GetSingle()
            : defaultValue;

    public static void SetString(string key, string value) => Set(key, value ?? "");
    public static void SetInt(string key, int value) => Set(key, value);
    public static void SetFloat(string key, float value) => Set(key, float.IsFinite(value) ? value : 0f);

    public static void DeleteKey(string key) => isChanged |= Values.Remove(key);

    public static void DeleteAll()
    {
        Values.Clear();
        isChanged = true;
    }

    /// <summary>Writes the values at once. This also happens when the game ends.</summary>
    public static void Save()
    {
        if (!isChanged || values == null)
        {
            return;
        }
        isChanged = false;
        try
        {
            string path = FilePath();
            Directory.CreateDirectory(Path.GetDirectoryName(path)!);
            // Replaced in one step, so that a crash does not leave half a file.
            string temporary = path + ".tmp";
            File.WriteAllText(temporary, JsonSerializer.Serialize(values, new JsonSerializerOptions { WriteIndented = true }));
            File.Move(temporary, path, true);
        }
        catch (Exception exception) when (exception is IOException or UnauthorizedAccessException)
        {
            Debug.LogError($"PlayerPrefs could not be saved: {exception.Message}");
        }
    }

    /// <summary>Forgets the values, so that they are read again.</summary>
    internal static void Clear()
    {
        values = null;
        isChanged = false;
    }

    private static void Set<T>(string key, T value)
    {
        Values[key] = JsonSerializer.SerializeToElement(value);
        isChanged = true;
    }

    private static Dictionary<string, JsonElement> Read()
    {
        try
        {
            string path = FilePath();
            if (File.Exists(path))
            {
                return JsonSerializer.Deserialize<Dictionary<string, JsonElement>>(File.ReadAllText(path)) ?? [];
            }
        }
        catch (Exception exception) when (exception is IOException or UnauthorizedAccessException or JsonException)
        {
            Debug.LogError($"PlayerPrefs could not be read: {exception.Message}");
        }
        return [];
    }

    private static string FilePath()
    {
        string folder = Environment.GetFolderPath(
            Environment.SpecialFolder.ApplicationData, Environment.SpecialFolderOption.DoNotVerify);
        return Path.Combine(folder, Folder(Native.CompanyName), Folder(Native.ProductName), "PlayerPrefs.json");
    }

    /// <summary>Names can contain characters that folders cannot have.</summary>
    private static string Folder(string name)
    {
        string cleaned = string.Join("_", name.Split([.. Path.GetInvalidFileNameChars(), '/', '\\', ':'])).Trim(' ', '.');
        return cleaned.Length > 0 ? cleaned : "Unnamed";
    }
}
