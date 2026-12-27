namespace Engine;

/// <summary>Keys and mouse buttons.</summary>
// The engine refers to keys by number: keep this in the order of KEYS in
// engine_scripting/src/input.rs.
public enum KeyCode
{
    None,
    A, B, C, D, E, F, G, H, I, J, K, L, M, N, O, P, Q, R, S, T, U, V, W, X, Y, Z,
    Alpha0, Alpha1, Alpha2, Alpha3, Alpha4, Alpha5, Alpha6, Alpha7, Alpha8, Alpha9,
    F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12,
    UpArrow, DownArrow, LeftArrow, RightArrow,
    Space, Return, Escape, Tab, Backspace, Delete, Insert, Home, End, PageUp, PageDown,
    Minus, Equals, LeftBracket, RightBracket, Backslash, Semicolon, Quote, Comma, Period, Slash, BackQuote,
    LeftShift, LeftControl, LeftAlt,
    Mouse0, Mouse1, Mouse2,
}
