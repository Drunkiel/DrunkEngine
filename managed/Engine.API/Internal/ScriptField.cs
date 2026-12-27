using System;
using System.Collections.Generic;
using System.Reflection;
using System.Text.Json;

namespace Engine.Internal;

/// <summary>A field of a script that is shown in the Inspector and saved.</summary>
/// <remarks>
/// Values are JSON in the same form as those of engine components. References to
/// objects and their components are `{"object": id}`.
/// </remarks>
internal sealed class ScriptField
{
    private readonly FieldInfo info;
    private readonly string kind;

    private ScriptField(FieldInfo info, string kind)
    {
        this.info = info;
        this.kind = kind;
    }

    internal string Name => info.Name;
    private Type Type => info.FieldType;

    /// <summary>Fields of base classes come first.</summary>
    internal static ScriptField[] Collect(Type type)
    {
        const BindingFlags flags = BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.DeclaredOnly;
        var classes = new Stack<Type>();
        for (Type? current = type; current != null && current != typeof(MonoBehaviour); current = current.BaseType)
        {
            classes.Push(current);
        }
        var fields = new List<ScriptField>();
        foreach (Type current in classes)
        {
            foreach (FieldInfo field in current.GetFields(flags))
            {
                bool isSaved = (field.IsPublic || field.IsDefined(typeof(SerializeField)))
                    && !field.IsInitOnly
                    && !field.IsDefined(typeof(HideInInspector))
                    && !field.IsDefined(typeof(NonSerializedAttribute));
                if (isSaved && KindOf(field.FieldType) is { } kind)
                {
                    fields.Add(new ScriptField(field, kind));
                }
            }
        }
        return [.. fields];
    }

    /// <summary>Must match `FieldKind` in engine_scripting/src/classes.rs.</summary>
    private static string? KindOf(Type type)
    {
        if (type.IsEnum)
        {
            return "enum";
        }
        if (type == typeof(GameObject) || typeof(Component).IsAssignableFrom(type))
        {
            return "object";
        }
        return Type.GetTypeCode(type) switch
        {
            TypeCode.Boolean => "bool",
            TypeCode.SByte or TypeCode.Byte or TypeCode.Int16 or TypeCode.UInt16
                or TypeCode.Int32 or TypeCode.UInt32 or TypeCode.Int64 or TypeCode.UInt64 => "integer",
            TypeCode.Single or TypeCode.Double => "number",
            TypeCode.String => "text",
            _ when type == typeof(Vector2) => "vector2",
            _ when type == typeof(Vector3) => "vector3",
            _ when type == typeof(Color) => "color",
            _ => null,
        };
    }

    // Description for the editor

    /// <param name="writer">Receives the description.</param>
    /// <param name="instance">A script with the default values.</param>
    internal void Describe(Utf8JsonWriter writer, MonoBehaviour instance)
    {
        writer.WriteStartObject();
        writer.WriteString("name", Name);
        writer.WriteString("kind", kind);
        writer.WritePropertyName("default");
        WriteValue(writer, instance);
        if (info.GetCustomAttribute<HeaderAttribute>() is { } header)
        {
            writer.WriteString("header", header.header);
        }
        if (info.GetCustomAttribute<TooltipAttribute>() is { } tooltip)
        {
            writer.WriteString("tooltip", tooltip.tooltip);
        }
        if (kind == "integer")
        {
            (double min, double max) = Limits(Type);
            WriteRange(writer, min, max);
        }
        else if (info.GetCustomAttribute<RangeAttribute>() is { } range && kind == "number")
        {
            WriteRange(writer, range.min, range.max);
        }
        if (kind == "enum")
        {
            writer.WriteStartArray("options");
            foreach (string option in Enum.GetNames(Type))
            {
                writer.WriteStringValue(option);
            }
            writer.WriteEndArray();
        }
        if (kind == "object")
        {
            writer.WriteString("type_name", Type.Name);
            WriteAccepted(writer);
        }
        writer.WriteEndObject();
    }

    private static void WriteRange(Utf8JsonWriter writer, double min, double max)
    {
        writer.WriteStartArray("range");
        writer.WriteNumberValue(min);
        writer.WriteNumberValue(max);
        writer.WriteEndArray();
    }

    private (double Min, double Max) Limits(Type type)
    {
        (double min, double max) = Type.GetTypeCode(type) switch
        {
            TypeCode.SByte => (sbyte.MinValue, sbyte.MaxValue),
            TypeCode.Byte => (byte.MinValue, byte.MaxValue),
            TypeCode.Int16 => (short.MinValue, short.MaxValue),
            TypeCode.UInt16 => (ushort.MinValue, ushort.MaxValue),
            TypeCode.UInt32 => (uint.MinValue, uint.MaxValue),
            TypeCode.UInt64 => (0.0, 1e15),
            TypeCode.Int64 => (-1e15, 1e15),
            _ => ((double)int.MinValue, int.MaxValue),
        };
        return info.GetCustomAttribute<RangeAttribute>() is { } range
            ? (Math.Max(min, range.min), Math.Min(max, range.max))
            : (min, max);
    }

    /// <summary>Which components an object needs to be used for this field.</summary>
    private void WriteAccepted(Utf8JsonWriter writer)
    {
        if (Type == typeof(GameObject) || Type.IsAssignableFrom(typeof(Transform)))
        {
            // Every object can be used.
            return;
        }
        if (Type.GetCustomAttribute<NativeComponentAttribute>() is { } native)
        {
            writer.WriteString("component", native.Id);
            return;
        }
        writer.WriteStartArray("scripts");
        foreach (ScriptType script in ScriptType.All)
        {
            if (Type.IsAssignableFrom(script.Type))
            {
                writer.WriteStringValue(script.Name);
            }
        }
        writer.WriteEndArray();
    }

    // Values

    internal void WriteValue(Utf8JsonWriter writer, MonoBehaviour script)
    {
        object? value = info.GetValue(script);
        switch (value)
        {
            case Enum:
                writer.WriteStringValue(value.ToString());
                break;
            case bool boolean:
                writer.WriteBooleanValue(boolean);
                break;
            case float number:
                WriteNumber(writer, number);
                break;
            case double number:
                writer.WriteNumberValue(double.IsFinite(number) ? number : 0.0);
                break;
            case ulong number:
                writer.WriteNumberValue(number);
                break;
            case string text:
                writer.WriteStringValue(text);
                break;
            case Vector2 vector:
                WriteList(writer, vector.x, vector.y);
                break;
            case Vector3 vector:
                WriteList(writer, vector.x, vector.y, vector.z);
                break;
            case Color color:
                writer.WriteStartObject();
                writer.WritePropertyName("r");
                WriteNumber(writer, color.r);
                writer.WritePropertyName("g");
                WriteNumber(writer, color.g);
                writer.WritePropertyName("b");
                WriteNumber(writer, color.b);
                writer.WriteEndObject();
                break;
            case GameObject gameObject when gameObject != null:
                WriteReference(writer, gameObject);
                break;
            case Component component when component != null && component.Owner is { } owner:
                WriteReference(writer, owner);
                break;
            case null when kind == "text":
                writer.WriteStringValue("");
                break;
            case null or Object:
                writer.WriteNullValue();
                break;
            default:
                writer.WriteNumberValue(Convert.ToInt64(value));
                break;
        }
    }

    /// <summary>Leaves the field as it is if the value does not fit, for example because
    /// its type has changed.</summary>
    internal void ReadValue(JsonElement json, MonoBehaviour script)
    {
        try
        {
            info.SetValue(script, Parse(json));
        }
        catch (Exception exception) when (exception is InvalidOperationException or FormatException or OverflowException or KeyNotFoundException)
        {
            Debug.LogWarning($"The saved value of `{script.GetType().Name}.{Name}` does not fit and is ignored.");
        }
    }

    private object? Parse(JsonElement json) => kind switch
    {
        "enum" => Enum.TryParse(Type, json.GetString(), out object? option) ? option : throw new FormatException(),
        "bool" => json.GetBoolean(),
        "integer" when Type == typeof(ulong) => json.GetUInt64(),
        "integer" => Convert.ChangeType(json.GetInt64(), Type),
        "number" => Convert.ChangeType(json.GetDouble(), Type),
        "text" => json.GetString(),
        "vector2" => new Vector2(json[0].GetSingle(), json[1].GetSingle()),
        "vector3" => new Vector3(json[0].GetSingle(), json[1].GetSingle(), json[2].GetSingle()),
        "color" => new Color(
            json.GetProperty("r").GetSingle(),
            json.GetProperty("g").GetSingle(),
            json.GetProperty("b").GetSingle()),
        _ => json.ValueKind == JsonValueKind.Null ? null : FindReference(json.GetProperty("object").GetUInt64()),
    };

    private Object? FindReference(ulong id)
    {
        GameObject? gameObject = ObjectTable.Get(id);
        return Type == typeof(GameObject) ? gameObject : gameObject?.GetComponent(Type);
    }

    private static void WriteReference(Utf8JsonWriter writer, GameObject gameObject)
    {
        writer.WriteStartObject();
        writer.WriteNumber("object", gameObject.Id);
        writer.WriteEndObject();
    }

    private static void WriteList(Utf8JsonWriter writer, params ReadOnlySpan<float> values)
    {
        writer.WriteStartArray();
        foreach (float value in values)
        {
            WriteNumber(writer, value);
        }
        writer.WriteEndArray();
    }

    /// <summary>JSON has no infinity.</summary>
    private static void WriteNumber(Utf8JsonWriter writer, float value) =>
        writer.WriteNumberValue(float.IsFinite(value) ? value : 0f);
}
