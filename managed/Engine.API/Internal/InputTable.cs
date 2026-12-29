using System;
using System.Collections.Generic;
using System.Text;
using System.Text.Json;

namespace Engine.Internal;

/// <summary>The input actions of the running game.</summary>
internal static class InputTable
{
    /// <summary>A control scheme with the kinds of its devices.</summary>
    internal sealed record Scheme(string Name, string[] Devices);

    /// <summary>The contents of a file.</summary>
    internal sealed class Entry
    {
        public string Name = "";
        public InputActionMap[] Maps = [];
        public Scheme[] Schemes = [];
        /// <summary>By id.</summary>
        public Dictionary<string, InputAction> Actions { get; } = [];
    }

    // The callbacks of actions refer to scripts, so everything must be empty before the game
    // can be unloaded.
    private static Dictionary<ulong, Entry>? entries;
    private static readonly List<InputAction> actions = [];
    private static ActionData[] data = [];
    private static ActionEvent[] events = [];
    private static int eventCount;
    private static ActionData unknown;

    internal static void Clear()
    {
        entries = null;
        actions.Clear();
        data = [];
        events = [];
        eventCount = 0;
        InputActionRebindingExtensions.Clear();
    }

    /// <summary>Copies the state for the next frame.</summary>
    internal static void SetFrame(ReadOnlySpan<ActionData> newData, ReadOnlySpan<ActionEvent> newEvents)
    {
        if (data.Length != newData.Length)
        {
            data = new ActionData[newData.Length];
        }
        newData.CopyTo(data);
        if (events.Length < newEvents.Length)
        {
            events = new ActionEvent[newEvents.Length * 2];
        }
        newEvents.CopyTo(events);
        eventCount = newEvents.Length;
    }

    /// <summary>Calls the callbacks for everything that happened since the last frame.</summary>
    internal static void Dispatch()
    {
        for (int i = 0; i < eventCount; i++)
        {
            ActionEvent message = events[i];
            Load();
            InputAction action = actions[message.Action];
            action.Send(message);
            PlayerInputs.Send(action, message);
        }
        eventCount = 0;
    }

    internal static ref ActionData Data(int action)
    {
        // Before the first frame.
        if (action >= data.Length)
        {
            Array.Resize(ref data, actions.Count);
            for (int i = 0; i < data.Length; i++)
            {
                data[i].Flags = ActionFlags.Enabled;
            }
        }
        return ref action < data.Length ? ref data[action] : ref unknown;
    }

    internal static InputActionAsset Asset(ulong id) => new(id);

    internal static Entry Find(ulong id)
    {
        Load();
        return entries!.TryGetValue(id, out Entry? entry)
            ? entry
            : throw new InvalidOperationException(
                "The file with these input actions does not exist any more, or the game is not running yet. "
                + "Use input actions in Awake, Start and later, but not in constructors.");
    }

    /// <summary>Reads the files once per game, when they are needed.</summary>
    private static void Load()
    {
        if (entries != null)
        {
            return;
        }
        var loaded = new Dictionary<ulong, Entry>();
        using JsonDocument document = JsonDocument.Parse(Native.GetInputAssets());
        foreach (JsonElement json in document.RootElement.EnumerateArray())
        {
            ulong id = json.GetProperty("id").GetUInt64();
            loaded.Add(id, Read(json, new InputActionAsset(id)));
        }
        entries = loaded;
    }

    private static Entry Read(JsonElement json, InputActionAsset asset)
    {
        JsonElement file = json.GetProperty("file");
        var entry = new Entry { Name = Text(json, "name") };
        var maps = new List<InputActionMap>();
        foreach (JsonElement mapJson in file.GetProperty("maps").EnumerateArray())
        {
            var bindings = new List<InputBinding>();
            foreach (JsonElement binding in mapJson.GetProperty("bindings").EnumerateArray())
            {
                bindings.Add(new InputBinding
                {
                    name = Text(binding, "name"),
                    id = Text(binding, "id"),
                    path = Text(binding, "path"),
                    interactions = Text(binding, "interactions"),
                    processors = Text(binding, "processors"),
                    groups = Text(binding, "groups"),
                    action = Text(binding, "action"),
                    isComposite = binding.GetProperty("isComposite").GetBoolean(),
                    isPartOfComposite = binding.GetProperty("isPartOfComposite").GetBoolean(),
                });
            }
            var map = new InputActionMap(asset, maps.Count, Text(mapJson, "name"), Text(mapJson, "id"), [.. bindings]);
            var mapActions = new List<InputAction>();
            foreach (JsonElement action in mapJson.GetProperty("actions").EnumerateArray())
            {
                string name = Text(action, "name");
                var indices = new List<int>();
                for (int i = 0; i < bindings.Count; i++)
                {
                    if (bindings[i].action == name)
                    {
                        indices.Add(i);
                    }
                }
                var type = Enum.Parse<InputActionType>(Text(action, "type"));
                var created = new InputAction(
                    map, actions.Count, name, Text(action, "id"), type, Text(action, "expectedControlType"), [.. indices]);
                mapActions.Add(created);
                // In the same order as in the engine, so that the positions are the same.
                actions.Add(created);
                entry.Actions[created.id] = created;
            }
            map.actions = [.. mapActions];
            maps.Add(map);
        }
        entry.Maps = [.. maps];
        var schemes = new List<Scheme>();
        foreach (JsonElement scheme in file.GetProperty("controlSchemes").EnumerateArray())
        {
            var devices = new List<string>();
            foreach (JsonElement device in scheme.GetProperty("devices").EnumerateArray())
            {
                devices.Add(Text(device, "devicePath").Trim('<', '>'));
            }
            schemes.Add(new Scheme(Text(scheme, "name"), [.. devices]));
        }
        entry.Schemes = [.. schemes];
        return entry;
    }

    private static string Text(JsonElement json, string name) => json.GetProperty(name).GetString() ?? "";
}

/// <summary>Input for the classes that the editor generates.</summary>
public static class InputCalls
{
    public static InputActionAsset Asset(ulong id) => InputTable.Asset(id);

    public static InputActionMap? CurrentMap(GameObject player) => PlayerInputs.Find(player.Id)?.Map;

    public static void SwitchMap(GameObject player, string name) => PlayerInputs.SwitchMap(player.Id, name);

    public static string? ControlScheme(GameObject player) => PlayerInputs.Find(player.Id)?.Scheme;

    /// <summary>`Open door` becomes `OpenDoor`. Must do the same as `identifier` in
    /// engine_scripting/src/input_class.rs.</summary>
    internal static string Identifier(string name)
    {
        var result = new StringBuilder();
        bool startsWord = true;
        foreach (char letter in name)
        {
            if (!char.IsLetterOrDigit(letter) && letter != '_')
            {
                startsWord = true;
                continue;
            }
            result.Append(startsWord ? char.ToUpperInvariant(letter) : letter);
            startsWord = false;
        }
        return result.ToString();
    }
}
