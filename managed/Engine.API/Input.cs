using System;
using Engine.Internal;

namespace Engine;

/// <summary>Keyboard and mouse, while the Game window has the focus.</summary>
public static class Input
{
    private static InputState state;

    /// <summary>In pixels from the bottom left corner of the picture.</summary>
    public static Vector3 mousePosition => new(state.MouseX, state.MouseY, 0f);
    public static Vector2 mouseScrollDelta => new(state.ScrollX, state.ScrollY);
    public static bool anyKey => (state.Held.Low | state.Held.High) != 0;
    public static bool anyKeyDown => (state.Pressed.Low | state.Pressed.High) != 0;

    /// <summary>Whether the key is held down.</summary>
    public static bool GetKey(KeyCode key) => state.Held.Contains((int)key);

    /// <summary>Whether the key was pressed in this frame.</summary>
    public static bool GetKeyDown(KeyCode key) => state.Pressed.Contains((int)key);

    /// <summary>Whether the key was released in this frame.</summary>
    public static bool GetKeyUp(KeyCode key) => state.Released.Contains((int)key);

    /// <summary>0 is the left button, 1 the right one and 2 the middle one.</summary>
    public static bool GetMouseButton(int button) => GetKey(ButtonKey(button));
    public static bool GetMouseButtonDown(int button) => GetKeyDown(ButtonKey(button));
    public static bool GetMouseButtonUp(int button) => GetKeyUp(ButtonKey(button));

    /// <summary>The value of an axis from the Project Settings, from -1 to 1, or of
    /// "Mouse X", "Mouse Y" or "Mouse ScrollWheel".</summary>
    public static float GetAxisRaw(string axisName)
    {
        switch (axisName)
        {
            case "Mouse X": return state.MouseDeltaX * 0.05f;
            case "Mouse Y": return state.MouseDeltaY * 0.05f;
            case "Mouse ScrollWheel": return state.ScrollY * 0.1f;
        }
        float value = Native.GetAxis(axisName);
        if (float.IsNaN(value))
        {
            throw new ArgumentException($"The axis `{axisName}` does not exist. Add it in Project Settings, Input.");
        }
        return value;
    }

    /// <summary>The same as <see cref="GetAxisRaw"/>; the value is not smoothed.</summary>
    public static float GetAxis(string axisName) => GetAxisRaw(axisName);

    /// <summary>Whether the positive key of an axis is held down.</summary>
    public static bool GetButton(string buttonName) => GetAxisRaw(buttonName) > 0f;

    internal static void SetState(in InputState newState) => state = newState;

    private static KeyCode ButtonKey(int button) => button is >= 0 and <= 2
        ? KeyCode.Mouse0 + button
        : throw new ArgumentOutOfRangeException(nameof(button), "Mouse buttons are numbered from 0 to 2.");
}

/// <summary>Size of the picture in the Game window.</summary>
public static class Screen
{
    public static int width { get; internal set; }
    public static int height { get; internal set; }
}
