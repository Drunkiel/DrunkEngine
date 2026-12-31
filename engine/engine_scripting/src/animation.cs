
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

        // Root motion

        /// <summary>How far the animation moves the object in this frame, in the world. For
        /// `OnAnimatorMove`, but it can always be read.</summary>
        public Vector3 deltaPosition => GetDeltaPosition();

        /// <summary>How much the animation turns the object in this frame:
        /// `deltaRotation * transform.rotation` is the new rotation.</summary>
        public Quaternion deltaRotation => GetDeltaRotation();

        /// <summary>The speed of the movement in the last frame, per second.</summary>
        public Vector3 velocity
        {
            get
            {
                float time = GetDeltaTime();
                return time > 0f ? deltaPosition / time : Vector3.zero;
            }
        }

        /// <summary>In radians per second.</summary>
        public Vector3 angularVelocity
        {
            get
            {
                float time = GetDeltaTime();
                if (time <= 0f)
                {
                    return Vector3.zero;
                }
                Quaternion turn = deltaRotation;
                // The same rotation the short way.
                float sign = turn.w < 0f ? -1f : 1f;
                var axis = new Vector3(turn.x * sign, turn.y * sign, turn.z * sign);
                float angle = 2f * Mathf.Atan2(axis.magnitude, turn.w * sign);
                return axis.normalized * (angle / time);
            }
        }

        /// <summary>Where the animation wants the object to be.</summary>
        public Vector3 rootPosition => transform.position + deltaPosition;

        public Quaternion rootRotation => deltaRotation * transform.rotation;

        /// <summary>Whether any clip of the controller moves the object.</summary>
        public bool hasRootMotion => GetHasRootMotion();

        // Persons and inverse kinematics

        /// <summary>Whether the bones are those of a person.</summary>
        public bool isHuman => GetIsHuman();

        /// <summary>How high the hips are above the ground, in the size of the model.</summary>
        public float humanScale => GetHumanScale();

        /// <summary>The object of a bone, or null if the model does not have it.</summary>
        public Transform GetBoneTransform(HumanBodyBones humanBoneId) =>
            AnimatorCalls.Object(GetBoneObject((int)humanBoneId));

        /// <summary>Changes a bone after the animation. Only in `OnAnimatorIK`.</summary>
        public void SetBoneLocalRotation(HumanBodyBones humanBoneId, Quaternion rotation) =>
            SetBoneRotation((int)humanBoneId, rotation);

        /// <summary>Where the animation has put a hand or a foot.</summary>
        public Vector3 GetIKPosition(AvatarIKGoal goal) => AnimatorCalls.Object(GetBoneObject(Bone(goal)))?.position ?? Vector3.zero;

        public Quaternion GetIKRotation(AvatarIKGoal goal) => AnimatorCalls.Object(GetBoneObject(Bone(goal)))?.rotation ?? Quaternion.identity;

        /// <summary>Where a hand or a foot should be. Only in `OnAnimatorIK`, in every frame,
        /// together with a weight.</summary>
        public void SetIKPosition(AvatarIKGoal goal, Vector3 goalPosition) => SetIkGoalPosition((int)goal, goalPosition);

        /// <param name="value">0 is the animation, 1 the goal.</param>
        public void SetIKPositionWeight(AvatarIKGoal goal, float value) => SetIkGoalPositionWeight((int)goal, value);

        public void SetIKRotation(AvatarIKGoal goal, Quaternion goalRotation) => SetIkGoalRotation((int)goal, goalRotation);

        public void SetIKRotationWeight(AvatarIKGoal goal, float value) => SetIkGoalRotationWeight((int)goal, value);

        /// <summary>A point that an elbow or a knee bends towards.</summary>
        public void SetIKHintPosition(AvatarIKHint hint, Vector3 hintPosition) => SetIkHint((int)hint, hintPosition);

        public void SetIKHintPositionWeight(AvatarIKHint hint, float value) => SetIkHintWeight((int)hint, value);

        /// <summary>How much the person looks at the point of `SetLookAtPosition`.</summary>
        /// <param name="clampWeight">0 allows every direction, 1 only straight ahead.</param>
        public void SetLookAtWeight(float weight, float bodyWeight = 0f, float headWeight = 1f, float eyesWeight = 0f, float clampWeight = 0.5f)
        {
            SetLookAtWeights(weight, bodyWeight, headWeight);
            SetLookAtLimits(eyesWeight, clampWeight);
        }

        private static int Bone(AvatarIKGoal goal) => (int)(goal switch
        {
            AvatarIKGoal.LeftFoot => HumanBodyBones.LeftFoot,
            AvatarIKGoal.RightFoot => HumanBodyBones.RightFoot,
            AvatarIKGoal.LeftHand => HumanBodyBones.LeftHand,
            _ => HumanBodyBones.RightHand,
        });
    }
}
