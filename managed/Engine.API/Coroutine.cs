using System;
using System.Collections;
using System.Collections.Generic;

namespace Engine;

/// <summary>Something a coroutine can wait for with <c>yield return</c>.</summary>
public abstract class YieldInstruction;

/// <summary>Continues after a time that depends on <see cref="Time.timeScale"/>.</summary>
public sealed class WaitForSeconds(float seconds) : YieldInstruction
{
    internal float Seconds { get; } = seconds;
}

/// <summary>Continues at the end of the frame, after LateUpdate.</summary>
public sealed class WaitForEndOfFrame : YieldInstruction;

/// <summary>Continues after the next FixedUpdate.</summary>
public sealed class WaitForFixedUpdate : YieldInstruction;

/// <summary>Base for own instructions. The coroutine waits while
/// <see cref="keepWaiting"/> is true.</summary>
public abstract class CustomYieldInstruction : IEnumerator
{
    public abstract bool keepWaiting { get; }

    public object? Current => null;
    public bool MoveNext() => keepWaiting;
    public virtual void Reset()
    {
    }
}

public sealed class WaitUntil(Func<bool> predicate) : CustomYieldInstruction
{
    public override bool keepWaiting => !predicate();
}

public sealed class WaitWhile(Func<bool> predicate) : CustomYieldInstruction
{
    public override bool keepWaiting => predicate();
}

/// <summary>Like <see cref="WaitForSeconds"/>, but not changed by
/// <see cref="Time.timeScale"/>.</summary>
public sealed class WaitForSecondsRealtime(float time) : CustomYieldInstruction
{
    private float end = -1f;

    public override bool keepWaiting
    {
        get
        {
            if (end < 0f)
            {
                end = Time.unscaledTime + time;
            }
            if (Time.unscaledTime < end)
            {
                return true;
            }
            // So that the instruction can be used again.
            end = -1f;
            return false;
        }
    }
}

/// <summary>When a coroutine continues.</summary>
internal enum CoroutineStep
{
    Update,
    FixedUpdate,
    EndOfFrame,
}

/// <summary>A running coroutine. Another coroutine can wait for it.</summary>
public sealed class Coroutine : YieldInstruction
{
    /// <summary>The routine, and those it waits for on top.</summary>
    private readonly Stack<IEnumerator> routines = new();
    private Coroutine? waitsFor;
    private double continueAt;
    private int lastFrame = -1;

    internal Coroutine(IEnumerator routine) => routines.Push(routine);

    internal bool IsDone { get; private set; }
    internal CoroutineStep Step { get; private set; }

    /// <summary>Whether it can continue. After a plain `yield return null` that is not
    /// before the next frame.</summary>
    internal bool IsReady =>
        waitsFor is not { IsDone: false }
        && Time.timeAsDouble >= continueAt
        && (Step != CoroutineStep.Update || lastFrame != Time.frameCount);

    internal bool Runs(IEnumerator routine) => routines.Contains(routine);

    internal void Stop() => IsDone = true;

    /// <summary>Runs until the next yield.</summary>
    internal void Advance()
    {
        waitsFor = null;
        Step = CoroutineStep.Update;
        lastFrame = Time.frameCount;
        while (!IsDone && routines.TryPeek(out IEnumerator? routine))
        {
            if (!routine.MoveNext())
            {
                routines.Pop();
                // The routine below continues in the same frame.
                continue;
            }
            switch (routine.Current)
            {
                case IEnumerator inner:
                    routines.Push(inner);
                    continue;
                case Coroutine other:
                    waitsFor = other;
                    break;
                case WaitForSeconds wait:
                    continueAt = Time.timeAsDouble + wait.Seconds;
                    break;
                case WaitForEndOfFrame:
                    Step = CoroutineStep.EndOfFrame;
                    break;
                case WaitForFixedUpdate:
                    Step = CoroutineStep.FixedUpdate;
                    break;
            }
            return;
        }
        IsDone = true;
    }
}
