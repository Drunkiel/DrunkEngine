using Engine;

/// The controller has the states Idle and Wave, a trigger Wave and a number Speed. The clip of
/// Wave moves `height` from 0 to 10 in a second and has two events.
public class AnimationProbe : MonoBehaviour
{
    public RuntimeAnimatorController controller;
    public float height = 2f;
    public string results = "";
    Animator animator;
    static readonly int wave = Animator.StringToHash("Wave");

    void Start()
    {
        animator = GetComponent<Animator>();
        if (animator.runtimeAnimatorController != controller || controller.name != "Hero")
        {
            results += "wrong controller;";
        }
        if (Resources.Load<RuntimeAnimatorController>("Animations/Hero") != controller)
        {
            results += "not loaded;";
        }
        animator.SetFloat("Speed", 1.5f);
        animator.SetFloat("Speed", 3.5f, 0f, 1f);
        if (animator.GetFloat(Animator.StringToHash("Speed")) != 3.5f || animator.GetLayerIndex("Base Layer") != 0)
        {
            results += "wrong parameter;";
        }
        if (!animator.HasState(0, wave) || animator.HasState(0, 1))
        {
            results += "wrong states;";
        }
        animator.SetTrigger(wave);
    }

    void LateUpdate()
    {
        AnimatorStateInfo info = animator.GetCurrentAnimatorStateInfo(0);
        if (info.IsName("Wave") && height > 5f && !results.Contains("high"))
        {
            results += info.IsName("Base Layer.Wave") && info.length == 1f && info.speed == 1f ? "high;" : "wrong info;";
        }
    }

    void Step(int number) => results += "step " + number + ";";

    void Finished(AnimationEvent data)
    {
        results += data.functionName + data.stringParameter + ";";
        animator.CrossFadeInFixedTime("Idle", 0.2f);
    }
}
