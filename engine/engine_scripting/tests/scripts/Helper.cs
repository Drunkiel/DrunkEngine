using Engine;

namespace Tests
{
    public interface IThing { }

    [RequireComponent(typeof(MeshRenderer))]
    public class Helper : MonoBehaviour, IThing
    {
        public int number = 1;
        public string log = "";
        public bool awake { get; private set; }

        private void Awake()
        {
            awake = true;
        }

        private void OnEnable() => log += "enable,";
        private void OnDisable() => log += "disable,";
        private void OnDestroy() => log += "destroy,";
    }

    public abstract class NotListed : MonoBehaviour { }
}
