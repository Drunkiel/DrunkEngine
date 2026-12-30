using System;
using System.Runtime.InteropServices;
using Engine.Internal;

namespace Engine;

/// <summary>A file that says which animations an object plays, and when. The Animator window
/// changes it. Two objects for the same file are equal.</summary>
public sealed class RuntimeAnimatorController : IEquatable<RuntimeAnimatorController>
{
    internal ulong Id { get; }

    internal RuntimeAnimatorController(ulong id) => Id = id;

    /// <summary>Empty if the file does not exist any more.</summary>
    public string name => Native.GetAssetName(AssetKind.Controller, new AssetPart(Id, 0));

    public bool Equals(RuntimeAnimatorController? other) => other is not null && Id == other.Id;
    public override bool Equals(object? other) => Equals(other as RuntimeAnimatorController);
    public override int GetHashCode() => Id.GetHashCode();
    public override string ToString() => $"{name} (RuntimeAnimatorController)";
    public static bool operator ==(RuntimeAnimatorController? a, RuntimeAnimatorController? b) =>
        a is null ? b is null : a.Equals(b);
    public static bool operator !=(RuntimeAnimatorController? a, RuntimeAnimatorController? b) => !(a == b);
}

/// <summary>What a layer of an <see cref="T:Engine.Animator"/> plays.</summary>
/// <remarks>Must match `StateInfo` in engine_animation/src/instance.rs.</remarks>
[StructLayout(LayoutKind.Sequential)]
public readonly struct AnimatorStateInfo
{
    /// <summary>The hash of a name such as `Base Layer.Run`.</summary>
    public readonly int fullPathHash;
    public readonly int shortNameHash;
    public readonly int tagHash;
    /// <summary>How often the animation was played: 1.5 is the middle of the second
    /// time.</summary>
    public readonly float normalizedTime;
    /// <summary>In seconds, at the speed of the state.</summary>
    public readonly float length;
    public readonly float speed;
    /// <summary>The value of the parameter that changes the speed, or 1.</summary>
    public readonly float speedMultiplier;
    private readonly int isLooping;

    public bool loop => isLooping != 0;

    /// <param name="name">Such as `Run` or `Base Layer.Run`.</param>
    public bool IsName(string name)
    {
        int hash = AnimatorCalls.Hash(name);
        return hash == shortNameHash || hash == fullPathHash;
    }

    public bool IsTag(string tag) => AnimatorCalls.Hash(tag) == tagHash;
}

/// <summary>What an event of an animation passes to the method that it calls.</summary>
public sealed class AnimationEvent
{
    public string functionName = "";
    /// <summary>When it happens in the clip, in seconds.</summary>
    public float time;
    public float floatParameter;
    public int intParameter;
    public string stringParameter = "";
}
