using System;
using System.Buffers;
using System.Collections.Generic;
using System.Reflection;
using System.Runtime.CompilerServices;
using System.Text.Json;

namespace Engine.Internal;

/// <summary>
/// Runs the scripts of the game. The scene in the engine lists the scripts of every
/// object; this class keeps an instance for each of them.
/// </summary>
internal static class ScriptRunner
{
    /// <summary>In the order they were created. Destroyed scripts are removed at the
    /// beginning of a frame, so that indices stay valid while scripts run.</summary>
    private static readonly List<MonoBehaviour> scripts = [];
    private static readonly List<(Object Target, double Time)> destroyQueue = [];
    /// <summary>To report every missing class only once.</summary>
    private static readonly HashSet<string> missingClasses = [];
    private static ulong? knownRevision;

    // The game

    internal static void Start(float timeScale)
    {
        Clear();
        Time.Reset(timeScale);
        Random.Reset();
    }

    internal static void BeginFrame()
    {
        Time.frameCount++;
        if (scripts.Exists(script => script.IsDestroyed))
        {
            scripts.RemoveAll(script => script.IsDestroyed);
        }
        if (knownRevision != Native.ScriptsRevision)
        {
            Synchronize();
        }
        // The editor may have changed which objects are active, or removed some.
        RemoveMissingObjects();
        RefreshActive();
        // Before Start, so that it sees which actions are enabled.
        PlayerInputs.Update();
        int count = scripts.Count;
        for (int i = 0; i < count; i++)
        {
            StartIfNeeded(scripts[i]);
        }
        InputTable.Dispatch();
        UiDispatcher.Dispatch();
        InputActionRebindingExtensions.Update();
    }

    internal static void FixedUpdate()
    {
        float deltaTime = Time.deltaTime;
        Time.deltaTime = Time.fixedDeltaTime;
        ForEachRunning(state => state.FixedUpdate);
        AdvanceCoroutines(CoroutineStep.FixedUpdate);
        Time.deltaTime = deltaTime;
    }

    /// <summary>Calls OnCollisionEnter and similar methods for everything that happened
    /// in a step.</summary>
    internal static void SendCollisions(ReadOnlySpan<CollisionMessage> messages)
    {
        float deltaTime = Time.deltaTime;
        Time.deltaTime = Time.fixedDeltaTime;
        foreach (CollisionMessage message in messages)
        {
            // Earlier messages can have removed the objects.
            if (ObjectTable.Get(message.Receiver) is not { } receiver || !Native.Exists(message.Other))
            {
                continue;
            }
            int count = receiver.Scripts.Count;
            for (int i = 0; i < count && i < receiver.Scripts.Count; i++)
            {
                if (receiver.Scripts[i].State is { IsActive: true, Collisions: { } methods } && methods[message.Kind] is { } method)
                {
                    CollisionMessage copy = message;
                    Guard(() => method(copy));
                }
            }
        }
        Time.deltaTime = deltaTime;
    }

    /// <summary>Calls OnAnimatorMove or OnAnimatorIK on objects whose Animator has just made
    /// its pose.</summary>
    internal static void SendAnimatorMessages(ReadOnlySpan<ulong> ids, bool isIK)
    {
        foreach (ulong id in ids)
        {
            // Earlier ones can have removed it.
            if (!Native.Exists(id) || ObjectTable.Get(id) is not { } target)
            {
                continue;
            }
            foreach (MonoBehaviour script in target.Scripts.ToArray())
            {
                if (script.IsDestroyed || script.State is not { IsActive: true, IsStarted: true } state)
                {
                    continue;
                }
                if (isIK && state.AnimatorIK is { } method)
                {
                    // The bones belong to the first layer.
                    Guard(() => method(0));
                }
                else if (!isIK && state.AnimatorMove is { } move)
                {
                    Guard(move);
                }
            }
        }
    }

    internal static void Update()
    {
        ForEachRunning(state => state.Update);
        AdvanceCoroutines(CoroutineStep.Update);
    }

    internal static void LateUpdate()
    {
        ForEachRunning(state => state.LateUpdate);
        AdvanceCoroutines(CoroutineStep.EndOfFrame);
        // Destroying may add more objects to the end of the queue.
        for (int i = 0; i < destroyQueue.Count; i++)
        {
            if (destroyQueue[i].Time <= Time.timeAsDouble)
            {
                DestroyNow(destroyQueue[i].Target);
            }
        }
        destroyQueue.RemoveAll(entry => entry.Target == null);
    }

    internal static void Stop()
    {
        foreach (MonoBehaviour script in scripts.ToArray())
        {
            if (!script.IsDestroyed && script.State is { IsAwake: true })
            {
                Send(script, Message.OnApplicationQuit);
            }
        }
        foreach (MonoBehaviour script in scripts.ToArray())
        {
            EndScript(script);
        }
        Clear();
    }

    /// <summary>Ends all scripts, because another scene is about to be opened. Objects of the
    /// new one can have the same ids.</summary>
    internal static void LeaveScene()
    {
        foreach (MonoBehaviour script in scripts.ToArray())
        {
            EndScript(script);
        }
        scripts.Clear();
        destroyQueue.Clear();
        knownRevision = null;
        ObjectTable.Clear();
        PlayerInputs.Clear();
        UiDispatcher.Clear();
    }

    /// <summary>Forgets everything that belongs to the game.</summary>
    internal static void Clear()
    {
        scripts.Clear();
        destroyQueue.Clear();
        missingClasses.Clear();
        knownRevision = null;
        ObjectTable.Clear();
        InputTable.Clear();
        PlayerInputs.Clear();
        UiDispatcher.Clear();
        PlayerPrefs.Save();
        PlayerPrefs.Clear();
    }

    private static void ForEachRunning(Func<ScriptState, Action?> method)
    {
        int count = scripts.Count;
        for (int i = 0; i < count; i++)
        {
            if (scripts[i].State is { IsActive: true, IsStarted: true } state && method(state) is { } action)
            {
                Guard(action);
            }
        }
    }

    private static void AdvanceCoroutines(CoroutineStep step)
    {
        int count = scripts.Count;
        for (int i = 0; i < count; i++)
        {
            MonoBehaviour script = scripts[i];
            if (script.State is not { Coroutines.Count: > 0 } state)
            {
                continue;
            }
            int coroutineCount = state.Coroutines.Count;
            for (int c = 0; c < coroutineCount; c++)
            {
                Coroutine coroutine = state.Coroutines[c];
                if (!coroutine.IsDone && coroutine.Step == step && coroutine.IsReady)
                {
                    Advance(script, coroutine);
                }
            }
            state.Coroutines.RemoveAll(coroutine => coroutine.IsDone);
        }
    }

    internal static void Advance(MonoBehaviour script, Coroutine coroutine)
    {
        if (script.IsDestroyed)
        {
            coroutine.Stop();
            return;
        }
        if (!Guard(coroutine.Advance))
        {
            coroutine.Stop();
        }
    }

    // Creating scripts

    /// <summary>Creates and removes scripts to match the scene.</summary>
    private static void Synchronize()
    {
        knownRevision = Native.ScriptsRevision;
        ulong[] ids = Native.GetScriptObjects();
        Load(ids);
        var known = new HashSet<ulong>(ids);
        int count = scripts.Count;
        for (int i = 0; i < count; i++)
        {
            // All scripts of these objects were removed.
            if (!scripts[i].IsDestroyed && scripts[i].Owner is { } owner && !known.Contains(owner.Id))
            {
                Detach(scripts[i], owner);
            }
        }
    }

    /// <summary>Creates the scripts that the scene lists for these objects. Their
    /// methods are not called yet.</summary>
    private static List<MonoBehaviour> Load(ReadOnlySpan<ulong> ids)
    {
        var created = new List<MonoBehaviour>();
        var values = new List<JsonElement>();
        foreach (ulong id in ids)
        {
            if (ObjectTable.Get(id) is not { } gameObject)
            {
                continue;
            }
            using JsonDocument document = JsonDocument.Parse(Native.GetScripts(id));
            var listed = new HashSet<string>();
            foreach (JsonElement entry in document.RootElement.EnumerateArray())
            {
                string className = entry.GetProperty("class").GetString()!;
                listed.Add(className);
                if (gameObject.Scripts.Exists(script => script.GetType().FullName == className))
                {
                    continue;
                }
                if (ScriptType.Find(className) is not { } type)
                {
                    if (missingClasses.Add(className))
                    {
                        Debug.LogWarning($"The script `{className}` on `{gameObject.name}` does not exist.");
                    }
                    continue;
                }
                if (Create(type, gameObject) is { } script)
                {
                    script.InitializeEnabled(entry.GetProperty("enabled").GetBoolean());
                    created.Add(script);
                    values.Add(entry.GetProperty("values").Clone());
                }
            }
            foreach (MonoBehaviour script in gameObject.Scripts.ToArray())
            {
                if (!listed.Contains(script.GetType().FullName!))
                {
                    Detach(script, gameObject);
                }
            }
        }
        // Only now, because values can refer to any of the new scripts.
        for (int i = 0; i < created.Count; i++)
        {
            foreach (ScriptField field in created[i].State!.Type.Fields)
            {
                if (values[i].TryGetProperty(field.Name, out JsonElement value))
                {
                    field.ReadValue(value, created[i]);
                }
            }
        }
        return created;
    }

    /// <summary>Returns null if the constructor fails.</summary>
    private static MonoBehaviour? Create(ScriptType type, GameObject gameObject)
    {
        var script = (MonoBehaviour)RuntimeHelpers.GetUninitializedObject(type.Type);
        // Before the constructor, so that field initializers can use the object.
        script.Attach(gameObject);
        if (!Construct(type.Type, script))
        {
            return null;
        }
        script.State = new ScriptState(type, script);
        gameObject.Scripts.Add(script);
        scripts.Add(script);
        return script;
    }

    /// <summary>Runs the constructor of a script.</summary>
    internal static bool Construct(Type type, MonoBehaviour script)
    {
        const BindingFlags flags = BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic;
        ConstructorInfo? constructor = type.GetConstructor(flags, Type.EmptyTypes);
        if (constructor == null)
        {
            Debug.LogError($"The script `{type.FullName}` needs a constructor without parameters.");
            return false;
        }
        return Guard(() => constructor.Invoke(script, BindingFlags.DoNotWrapExceptions, null, null, null));
    }

    internal static MonoBehaviour AddScript(GameObject gameObject, Type type)
    {
        if (type.IsAbstract)
        {
            throw new ArgumentException($"{type.Name} is abstract and cannot be added.");
        }
        if (gameObject.Scripts.Find(script => script.GetType() == type) is { } existing)
        {
            Debug.LogWarning($"`{gameObject.name}` already has a {type.Name}. An object can have one of each type.");
            return existing;
        }
        foreach (RequireComponent requirement in type.GetCustomAttributes<RequireComponent>())
        {
            if (gameObject.GetComponent(requirement.requiredComponent) == null)
            {
                gameObject.AddComponent(requirement.requiredComponent);
            }
        }
        MonoBehaviour script = Create(ScriptType.Of(type), gameObject)
            ?? throw new InvalidOperationException($"The constructor of {type.Name} failed.");
        Native.AddScript(gameObject.Id, type.FullName!);
        RefreshActive(script);
        return script;
    }

    internal static GameObject Instantiate(GameObject source, Transform? parent, bool worldPositionStays, Vector3? position, Quaternion? rotation)
    {
        // The engine makes the copy, so it has to know the current values.
        foreach (ulong id in Native.GetDescendants(source.Id))
        {
            SaveValues(id);
        }
        ulong copyId = Native.Duplicate(source.Id);
        GameObject copy = ObjectTable.Get(copyId) ?? throw new InvalidOperationException("The object could not be copied.");
        copy.name = source.name + "(Clone)";
        Native.SetParent(copyId, parent != null ? parent.gameObject.Id : 0, worldPositionStays);
        return Place(copy, position, rotation);
    }

    internal static GameObject Instantiate(Prefab prefab, Transform? parent, Vector3? position, Quaternion? rotation)
    {
        GameObject? created = ObjectTable.Get(Native.CreatePrefab(prefab.Id, parent != null ? parent.gameObject.Id : 0));
        if (created == null)
        {
            throw new InvalidOperationException("The prefab does not exist any more or cannot be read.");
        }
        created.name = prefab.name + "(Clone)";
        return Place(created, position, rotation);
    }

    /// <summary>Moves a new object and calls Awake of the scripts on it and below it.</summary>
    private static GameObject Place(GameObject copy, Vector3? position, Quaternion? rotation)
    {
        if (position is { } newPosition)
        {
            copy.transform.position = newPosition;
        }
        if (rotation is { } newRotation)
        {
            copy.transform.rotation = newRotation;
        }
        foreach (MonoBehaviour script in Load(Native.GetDescendants(copy.Id)))
        {
            RefreshActive(script);
        }
        return copy;
    }

    // Active and inactive scripts

    /// <summary>Calls Awake, OnEnable and OnDisable where something has changed.</summary>
    internal static void RefreshActive()
    {
        int count = scripts.Count;
        for (int i = 0; i < count; i++)
        {
            RefreshActive(scripts[i]);
        }
    }

    private static void RefreshActive(MonoBehaviour script)
    {
        if (script.IsDestroyed || script.State is not { } state)
        {
            return;
        }
        bool isObjectActive = Native.IsActiveInHierarchy(script.gameObject.Id);
        if (isObjectActive && !state.IsAwake)
        {
            state.IsAwake = true;
            Send(script, Message.Awake);
            // Awake may have changed anything, including this script.
            RefreshActive(script);
            return;
        }
        bool isActive = isObjectActive && script.enabled;
        if (isActive != state.IsActive)
        {
            state.IsActive = isActive;
            Send(script, isActive ? Message.OnEnable : Message.OnDisable);
        }
        if (!isObjectActive)
        {
            script.StopAllCoroutines();
        }
    }

    private static void StartIfNeeded(MonoBehaviour script)
    {
        if (script.State is { IsActive: true, IsStarted: false } state)
        {
            state.IsStarted = true;
            Guard(() =>
            {
                if (state.Type.CallStart(script) is { } routine)
                {
                    script.StartCoroutine(routine);
                }
            });
        }
    }

    // Destroying

    internal static void DestroyLater(Object target, float delay)
    {
        if (target is Transform)
        {
            Debug.LogError("A Transform cannot be destroyed. Destroy its game object instead.");
            return;
        }
        destroyQueue.Add((target, Time.timeAsDouble + Mathf.Max(delay, 0f)));
    }

    internal static void DestroyNow(Object target)
    {
        if (target == null)
        {
            return;
        }
        switch (target)
        {
            case GameObject gameObject:
                ulong[] ids = Native.GetDescendants(gameObject.Id);
                foreach (ulong id in ids)
                {
                    foreach (MonoBehaviour script in ObjectTable.Get(id)?.Scripts.ToArray() ?? [])
                    {
                        EndScript(script);
                    }
                }
                foreach (ulong id in ids)
                {
                    ObjectTable.Remove(id);
                }
                Native.Remove(gameObject.Id);
                break;
            case MonoBehaviour script when script.Owner is { } owner:
                string className = script.GetType().FullName!;
                Detach(script, owner);
                Native.RemoveScript(owner.Id, className);
                break;
            case NativeComponent component:
                component.gameObject.RemoveNative(component);
                break;
        }
    }

    private static void Detach(MonoBehaviour script, GameObject owner)
    {
        EndScript(script);
        owner.Scripts.Remove(script);
    }

    /// <summary>Calls the last methods of a script.</summary>
    private static void EndScript(MonoBehaviour script)
    {
        if (script.IsDestroyed || script.State is not { } state)
        {
            return;
        }
        script.StopAllCoroutines();
        if (state.IsActive)
        {
            state.IsActive = false;
            Send(script, Message.OnDisable);
        }
        if (state.IsAwake)
        {
            Send(script, Message.OnDestroy);
        }
        state.IsActive = false;
        script.IsDestroyed = true;
    }

    /// <summary>Handles objects that were removed in the editor.</summary>
    private static void RemoveMissingObjects()
    {
        int count = scripts.Count;
        for (int i = 0; i < count; i++)
        {
            if (!scripts[i].IsDestroyed && scripts[i].Owner is { } owner && !Native.Exists(owner.Id))
            {
                EndScript(scripts[i]);
                ObjectTable.Remove(owner.Id);
            }
        }
    }

    // Values of fields

    /// <summary>Copies the values of all scripts of an object to the scene.</summary>
    internal static void SaveValues(ulong id)
    {
        if (ObjectTable.Get(id) is not { } gameObject)
        {
            return;
        }
        foreach (MonoBehaviour script in gameObject.Scripts)
        {
            if (script.IsDestroyed || script.State is not { } state)
            {
                continue;
            }
            var buffer = new ArrayBufferWriter<byte>();
            using (var writer = new Utf8JsonWriter(buffer))
            {
                writer.WriteStartObject();
                foreach (ScriptField field in state.Type.Fields)
                {
                    writer.WritePropertyName(field.Name);
                    field.WriteValue(writer, script);
                }
                writer.WriteEndObject();
            }
            Native.SetScript(id, state.Type.Name, script.enabled, buffer.WrittenSpan);
        }
    }

    internal static void SetValue(ulong id, string className, string fieldName, JsonElement value)
    {
        if (FindScript(id, className) is { State: { } state } script
            && Array.Find(state.Type.Fields, field => field.Name == fieldName) is { } field)
        {
            field.ReadValue(value, script);
        }
    }

    internal static void SetEnabled(ulong id, string className, bool enabled)
    {
        if (FindScript(id, className) is { } script)
        {
            script.enabled = enabled;
        }
    }

    private static MonoBehaviour? FindScript(ulong id, string className) =>
        ObjectTable.Get(id)?.Scripts.Find(script => !script.IsDestroyed && script.GetType().FullName == className);

    // Calling scripts

    private static void Send(MonoBehaviour script, Message message)
    {
        if (script.State?.Type.Bind(message, script) is { } method)
        {
            Guard(method);
        }
    }

    /// <summary>An exception in one script must not stop the others or the engine.</summary>
    internal static bool Guard(Action action)
    {
        try
        {
            action();
            return true;
        }
        catch (Exception exception)
        {
            Debug.LogException(exception);
            return false;
        }
    }
}
