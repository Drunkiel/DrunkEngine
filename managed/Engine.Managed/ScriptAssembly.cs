using System;
using System.Buffers;
using System.IO;
using System.Reflection;
using System.Runtime.CompilerServices;
using System.Runtime.Loader;
using System.Text.Json;
using Engine.Internal;

namespace Engine.Managed;

/// <summary>The compiled scripts of the game. They can be replaced while the engine is
/// running.</summary>
internal static class ScriptAssembly
{
    private static ScriptContext? context;

    /// <summary>Loads the scripts in place of the previous ones, which also resets their
    /// static fields. Returns a JSON description of them.</summary>
    internal static ReadOnlySpan<byte> Load(string path)
    {
        Unload();
        // The scripts are in `Library/Scripts` of the project.
        Debug.ProjectRoot = Path.GetFullPath("../..", Path.GetDirectoryName(path)!) + Path.DirectorySeparatorChar;
        context = new ScriptContext(Path.GetDirectoryName(path)!);
        // From memory, so that the compiler can replace the files.
        using var assembly = new MemoryStream(File.ReadAllBytes(path));
        string symbolsPath = Path.ChangeExtension(path, ".pdb");
        using MemoryStream? symbols = File.Exists(symbolsPath) ? new MemoryStream(File.ReadAllBytes(symbolsPath)) : null;
        ScriptType.Register(context.LoadFromStream(assembly, symbols));
        return Describe();
    }

    private static void Unload()
    {
        // Nothing may refer to the old types, or they stay in memory.
        ScriptRunner.Clear();
        ScriptType.Clear();
        ComponentTypes.Clear();
        context?.Unload();
        context = null;
    }

    private static ReadOnlySpan<byte> Describe()
    {
        var buffer = new ArrayBufferWriter<byte>();
        using var writer = new Utf8JsonWriter(buffer);
        writer.WriteStartArray();
        foreach (ScriptType type in ScriptType.All)
        {
            // Only for its default values.
            var instance = (MonoBehaviour)RuntimeHelpers.GetUninitializedObject(type.Type);
            ScriptRunner.Construct(type.Type, instance);

            writer.WriteStartObject();
            writer.WriteString("name", type.Name);
            writer.WriteStartArray("fields");
            foreach (ScriptField field in type.Fields)
            {
                field.Describe(writer, instance);
            }
            writer.WriteEndArray();
            WriteRequirements(writer, type.Type);
            writer.WriteNumber("messages", type.CollisionMessages);
            writer.WriteBoolean("animator_move", type.HasAnimatorMove);
            writer.WriteBoolean("animator_ik", type.HasAnimatorIK);
            writer.WriteStartArray("methods");
            foreach ((MethodInfo method, string parameter) in type.EventMethods())
            {
                writer.WriteStartObject();
                writer.WriteString("name", method.Name);
                writer.WriteString("parameter", parameter);
                writer.WriteEndObject();
            }
            writer.WriteEndArray();
            writer.WriteEndObject();
        }
        writer.WriteEndArray();
        writer.Flush();
        return buffer.WrittenSpan;
    }

    private static void WriteRequirements(Utf8JsonWriter writer, Type type)
    {
        writer.WriteStartArray("requires");
        foreach (RequireComponent requirement in type.GetCustomAttributes<RequireComponent>())
        {
            Type required = requirement.requiredComponent;
            writer.WriteStringValue(required.GetCustomAttribute<NativeComponentAttribute>()?.Id ?? required.FullName);
        }
        writer.WriteEndArray();
    }

    private sealed class ScriptContext(string folder) : AssemblyLoadContext("Scripts", isCollectible: true)
    {
        protected override Assembly? Load(AssemblyName name)
        {
            Assembly api = typeof(MonoBehaviour).Assembly;
            if (name.Name == api.GetName().Name)
            {
                return api;
            }
            // Libraries that the scripts use.
            string path = Path.Combine(folder, name.Name + ".dll");
            return File.Exists(path) ? LoadFromAssemblyPath(path) : null;
        }
    }
}
