use engine_project::sections::PhysicsSettings;
use engine_scene::{MAX_LAYER, glam::Vec3};
use rapier3d::geometry::{Group, InteractionGroups, InteractionTestMode};

const LAYERS: usize = MAX_LAYER as usize + 1;

#[derive(Clone, Debug, PartialEq)]
pub struct PhysicsConfig {
    pub gravity: Vec3,
    pub solver_iterations: usize,
    /// For every layer, one bit for each layer it collides with.
    layer_masks: [u32; LAYERS],
}

impl PhysicsConfig {
    pub fn new(settings: &PhysicsSettings) -> Self {
        let mask = |layer: usize| {
            (0..=MAX_LAYER)
                .filter(|other| settings.layers_collide(layer as u8, *other))
                .fold(0, |mask, other| mask | 1 << other)
        };
        Self {
            gravity: Vec3::from_array(settings.gravity.map(|value| value as f32)),
            solver_iterations: settings.solver_iterations.max(1) as usize,
            layer_masks: std::array::from_fn(mask),
        }
    }

    /// Rapier compares these before it does anything else with two colliders.
    pub(crate) fn groups(&self, layer: u8) -> InteractionGroups {
        let layer = usize::from(layer.min(MAX_LAYER));
        InteractionGroups::new(
            Group::from_bits_retain(1 << layer),
            Group::from_bits_retain(self.layer_masks[layer]),
            InteractionTestMode::And,
        )
    }

    pub(crate) fn has_other_layers(&self, other: &Self) -> bool {
        self.layer_masks != other.layer_masks
    }
}

impl Default for PhysicsConfig {
    fn default() -> Self {
        Self::new(&PhysicsSettings::default())
    }
}
