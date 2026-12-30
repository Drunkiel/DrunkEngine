
namespace Engine
{
    using Engine.Internal;

    public partial class Animator
    {
        /// <summary>The file with the states and transitions. Null for none.</summary>
        public RuntimeAnimatorController runtimeAnimatorController
        {
            get => controller;
            set => controller = value;
        }

        /// <summary>A number for the name of a parameter or state, which can be used in place
        /// of it and is faster.</summary>
        public static int StringToHash(string name) => AnimatorCalls.Hash(name);

        /// <summary>Changes a parameter slowly.</summary>
        /// <param name="dampTime">About how many seconds it takes.</param>
        /// <param name="deltaTime">Usually `Time.deltaTime`.</param>
        public void SetFloat(string name, float value, float dampTime, float deltaTime) =>
            SetFloat(StringToHash(name), value, dampTime, deltaTime);

        public void SetFloat(int id, float value, float dampTime, float deltaTime)
        {
            float part = dampTime > 0f ? 1f - Mathf.Exp(-deltaTime / dampTime) : 1f;
            SetFloat(id, Mathf.Lerp(GetFloat(id), value, part));
        }

        /// <summary>Shows a state at once.</summary>
        /// <param name="stateName">Such as `Run` or `Base Layer.Run`.</param>
        /// <param name="layer">-1 for the first layer with such a state.</param>
        /// <param name="normalizedTime">Where it begins, 1 is the end. Without it, a state that
        /// is active already goes on.</param>
        public void Play(string stateName, int layer = -1, float normalizedTime = float.NegativeInfinity) =>
            AnimatorCalls.Play(this, StringToHash(stateName), stateName, layer, normalizedTime);

        public void Play(int stateHash, int layer = -1, float normalizedTime = float.NegativeInfinity) =>
            AnimatorCalls.Play(this, stateHash, null, layer, normalizedTime);

        /// <summary>Changes to a state slowly.</summary>
        /// <param name="normalizedTransitionDuration">As a part of the current animation.</param>
        /// <param name="normalizedTimeOffset">Where the next animation begins.</param>
        public void CrossFade(string stateName, float normalizedTransitionDuration, int layer = -1, float normalizedTimeOffset = 0f) =>
            AnimatorCalls.CrossFade(this, StringToHash(stateName), stateName, normalizedTransitionDuration, false, layer, normalizedTimeOffset);

        public void CrossFade(int stateHash, float normalizedTransitionDuration, int layer = -1, float normalizedTimeOffset = 0f) =>
            AnimatorCalls.CrossFade(this, stateHash, null, normalizedTransitionDuration, false, layer, normalizedTimeOffset);

        /// <summary>Changes to a state in this many seconds.</summary>
        public void CrossFadeInFixedTime(string stateName, float fixedTransitionDuration, int layer = -1, float normalizedTimeOffset = 0f) =>
            AnimatorCalls.CrossFade(this, StringToHash(stateName), stateName, fixedTransitionDuration, true, layer, normalizedTimeOffset);

        public void CrossFadeInFixedTime(int stateHash, float fixedTransitionDuration, int layer = -1, float normalizedTimeOffset = 0f) =>
            AnimatorCalls.CrossFade(this, stateHash, null, fixedTransitionDuration, true, layer, normalizedTimeOffset);

        public bool HasState(int layerIndex, int stateID) => AnimatorCalls.HasState(this, layerIndex, stateID);

        public AnimatorStateInfo GetCurrentAnimatorStateInfo(int layerIndex) => AnimatorCalls.StateInfo(this, layerIndex, false);

        /// <summary>The state that a transition leads to. Empty without a transition.</summary>
        public AnimatorStateInfo GetNextAnimatorStateInfo(int layerIndex) => AnimatorCalls.StateInfo(this, layerIndex, true);
    }
}
