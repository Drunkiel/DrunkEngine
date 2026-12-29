using System;
using System.Collections.Generic;
using Engine.Internal;

namespace Engine;

/// <summary>A button of a gamepad. Triggers have values between 0 and 1.</summary>
public readonly struct ButtonControl
{
    private readonly int gamepad;
    private readonly int channel;

    internal ButtonControl(int gamepad, int channel)
    {
        this.gamepad = gamepad;
        this.channel = channel;
    }

    public unsafe float ReadValue()
    {
        GamepadState state = Gamepad.State(gamepad);
        return state.Values[channel];
    }

    public bool isPressed => ReadValue() >= 0.5f;
    public bool wasPressedThisFrame => ((Gamepad.State(gamepad).PressedThisFrame >> channel) & 1) != 0;
    public bool wasReleasedThisFrame => ((Gamepad.State(gamepad).ReleasedThisFrame >> channel) & 1) != 0;
}

/// <summary>A stick or the D-pad of a gamepad.</summary>
public readonly struct StickControl
{
    private readonly int gamepad;
    private readonly int channel;

    internal StickControl(int gamepad, int channel)
    {
        this.gamepad = gamepad;
        this.channel = channel;
    }

    /// <summary>Small movements around the center are ignored.</summary>
    public Vector2 ReadValue()
    {
        Vector2 value = ReadUnprocessedValue();
        // As for actions, see `dead_zone` in engine_input/src/controls.rs.
        float length = value.magnitude;
        return length <= 0.125f ? Vector2.zero : value / length * Mathf.Min((length - 0.125f) / 0.8f, 1f);
    }

    public unsafe Vector2 ReadUnprocessedValue()
    {
        GamepadState state = Gamepad.State(gamepad);
        return new Vector2(state.Values[channel], state.Values[channel + 1]);
    }
}

/// <summary>Reads a gamepad directly. Input actions are usually the better choice, because
/// they work with other devices, too.</summary>
public sealed class Gamepad
{
    private readonly int index;

    private Gamepad(int index) => this.index = index;

    /// <summary>The first gamepad, or null if there is none.</summary>
    public static Gamepad? current => Native.GetGamepad(0, out _) > 0 ? new Gamepad(0) : null;

    public static IReadOnlyList<Gamepad> all
    {
        get
        {
            var gamepads = new Gamepad[Native.GetGamepad(0, out _)];
            for (int i = 0; i < gamepads.Length; i++)
            {
                gamepads[i] = new Gamepad(i);
            }
            return gamepads;
        }
    }

    // In the order of `layouts::gamepad` in engine_input/src/controls.rs.
    public ButtonControl buttonSouth => new(index, 0);
    public ButtonControl buttonEast => new(index, 1);
    public ButtonControl buttonWest => new(index, 2);
    public ButtonControl buttonNorth => new(index, 3);
    public ButtonControl leftShoulder => new(index, 4);
    public ButtonControl rightShoulder => new(index, 5);
    public ButtonControl leftTrigger => new(index, 6);
    public ButtonControl rightTrigger => new(index, 7);
    public ButtonControl selectButton => new(index, 8);
    public ButtonControl startButton => new(index, 9);
    public ButtonControl leftStickButton => new(index, 10);
    public ButtonControl rightStickButton => new(index, 11);
    public StickControl dpad => new(index, 12);
    public StickControl leftStick => new(index, 14);
    public StickControl rightStick => new(index, 16);

    internal static GamepadState State(int index)
    {
        // Nothing is pressed on a gamepad that was disconnected.
        Native.GetGamepad(index, out GamepadState state);
        return state;
    }
}
