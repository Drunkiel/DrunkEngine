using System;
using System.Collections.Generic;
using System.Reflection;
using System.Text.Json;

namespace Engine.Internal;

/// <summary>Calls the methods of scripts for the `PlayerInput` components.</summary>
internal static class PlayerInputs
{
    /// <summary>The id of the component.</summary>
    private const string Component = "engine.player_input";
    /// <summary>User interfaces work no matter which map a player uses.</summary>
    private const string UiMap = "UI";

    internal sealed class Player
    {
        public required ulong Id;
        public required InputActionAsset Asset;
        public required bool IsBroadcast;
        public InputActionMap? Map;
        public string? Scheme;
    }

    private static readonly Dictionary<ulong, Player> players = [];
    private static ulong[] active = [];
    private static string lastDevice = "";

    internal static void Clear()
    {
        players.Clear();
        active = [];
        lastDevice = "";
    }

    /// <summary>Finds new players and changes of the device. Called in every frame.</summary>
    internal static void Update()
    {
        active = Native.GetPlayerInputs();
        if (active.Length == 0)
        {
            return;
        }
        string device = Native.GetLastDevice();
        bool isNewDevice = device != lastDevice;
        lastDevice = device;
        foreach (ulong id in active)
        {
            bool isNew = !players.ContainsKey(id);
            if (Find(id) is { } player && (isNew || isNewDevice))
            {
                UpdateScheme(player, isNew);
            }
        }
    }

    /// <summary>Null without a component or file.</summary>
    internal static Player? Find(ulong id)
    {
        if (players.TryGetValue(id, out Player? player))
        {
            return player;
        }
        if (Native.GetPlayerInput(id) is not { } text)
        {
            return null;
        }
        using JsonDocument document = JsonDocument.Parse(text);
        JsonElement json = document.RootElement;
        ulong asset = json.GetProperty("asset").GetUInt64();
        if (asset == 0)
        {
            return null;
        }
        player = new Player
        {
            Id = id,
            Asset = InputTable.Asset(asset),
            IsBroadcast = json.GetProperty("broadcast").GetBoolean(),
        };
        players.Add(id, player);
        string name = json.GetProperty("map").GetString() ?? "";
        IReadOnlyList<InputActionMap> maps = player.Asset.actionMaps;
        InputActionMap? first = name.Length > 0 ? player.Asset.FindActionMap(name) : maps.Count > 0 ? maps[0] : null;
        if (first == null)
        {
            Debug.LogWarning($"The Player Input uses the action map `{name}`, which does not exist in `{player.Asset.name}`.");
            return player;
        }
        foreach (InputActionMap map in maps)
        {
            if (map != first && map.name != UiMap)
            {
                map.Disable();
            }
        }
        first.Enable();
        player.Map = first;
        return player;
    }

    internal static void SwitchMap(ulong id, string name)
    {
        if (Find(id) is not { } player)
        {
            throw new InvalidOperationException("The Player Input has no actions. Choose a file in the Inspector.");
        }
        InputActionMap next = player.Asset.FindActionMap(name, true)!;
        if (player.Map != next)
        {
            if (player.Map?.name != UiMap)
            {
                player.Map?.Disable();
            }
            player.Map = next;
        }
        next.Enable();
    }

    /// <summary>Finds the control scheme for the device that was used last.</summary>
    private static void UpdateScheme(Player player, bool isNew)
    {
        InputTable.Scheme? scheme = Array.Find(
            InputTable.Find(player.Asset.Id).Schemes, scheme => Array.Exists(scheme.Devices, device => device == lastDevice));
        if (scheme != null && scheme.Name != player.Scheme)
        {
            player.Scheme = scheme.Name;
            if (!isNew)
            {
                Call(player, "OnControlsChanged", new InputValue(default));
            }
        }
    }

    /// <summary>Calls `OnJump` for the action `Jump`. As in Unity, buttons are only reported
    /// when they are pressed, and values also when they go back to zero.</summary>
    internal static void Send(InputAction action, in ActionEvent message)
    {
        bool isReported = message.Phase == 2 || (message.Phase == 3 && action.type == InputActionType.Value);
        if (!isReported || active.Length == 0)
        {
            return;
        }
        var value = new InputValue(message.Value);
        foreach (ulong id in active)
        {
            if (players.TryGetValue(id, out Player? player) && player.Map == action.actionMap)
            {
                Call(player, "On" + InputCalls.Identifier(action.name), value);
            }
        }
    }

    private static void Call(Player player, string method, InputValue value)
    {
        ulong[] ids = player.IsBroadcast ? Native.GetDescendants(player.Id) : [player.Id];
        foreach (ulong id in ids)
        {
            foreach (MonoBehaviour script in ObjectTable.Get(id)?.Scripts.ToArray() ?? [])
            {
                if (script.State is { IsActive: true } state)
                {
                    ScriptRunner.Guard(() => state.Type.CallInput(
                        script,
                        method,
                        type => type == typeof(InputValue) ? value : ObjectTable.Get(player.Id)?.GetComponent(type)));
                }
            }
        }
    }

    /// <summary>Whether a method for an action can have a parameter of this type.</summary>
    internal static bool IsArgument(Type type) =>
        type == typeof(InputValue) || type.GetCustomAttribute<NativeComponentAttribute>()?.Id == Component;
}
