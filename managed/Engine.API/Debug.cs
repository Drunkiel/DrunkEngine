using System;
using System.Text;
using Engine.Internal;

namespace Engine;

/// <summary>Writes to the Console window.</summary>
public static class Debug
{
    public static void Log(object? message) => Write(LogLevel.Info, message);
    public static void LogWarning(object? message) => Write(LogLevel.Warning, message);
    public static void LogError(object? message) => Write(LogLevel.Error, message);

    // `context` is accepted for familiarity; the Console does not link to objects.
    public static void Log(object? message, Object? context) => Log(message);
    public static void LogWarning(object? message, Object? context) => LogWarning(message);
    public static void LogError(object? message, Object? context) => LogError(message);

    /// <summary>Writes an exception with the lines of the scripts that led to it.</summary>
    public static void LogException(Exception exception)
    {
        var text = new StringBuilder($"{exception.GetType().Name}: {exception.Message}");
        for (Exception? inner = exception.InnerException; inner != null; inner = inner.InnerException)
        {
            text.Append($"\n{inner.GetType().Name}: {inner.Message}");
        }
        foreach (string line in exception.StackTrace?.Split('\n') ?? [])
        {
            // What happens inside the engine is of no interest.
            if (!line.TrimStart().StartsWith("at Engine."))
            {
                text.Append('\n').Append(ProjectRoot == "" ? line : line.Replace(ProjectRoot, ""));
            }
        }
        Write(LogLevel.Error, text);
    }

    /// <summary>Left out of file names. Ends with a separator.</summary>
    internal static string ProjectRoot { get; set; } = "";

    public static void Assert(bool condition, object? message = null)
    {
        if (!condition)
        {
            LogError(message ?? "Assertion failed");
        }
    }

    private static void Write(LogLevel level, object? message) => Native.Log(level, message?.ToString() ?? "Null");
}
