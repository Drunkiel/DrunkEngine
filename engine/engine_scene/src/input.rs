//! Components that connect input with objects.

use bevy_ecs::component::Component;
use bevy_reflect::{Reflect, std_traits::ReflectDefault};

use crate::{
    ObjectReference, RequiredComponent, assets::InputActionsReference, ui::RECT_TRANSFORM,
};

pub const EVENT_SYSTEM: &str = "engine.event_system";
pub const PLAYER_INPUT: &str = "engine.player_input";

/// Settings for how the player uses user interfaces. They work without it, too.
#[derive(Component, Clone, Debug, PartialEq, Reflect)]
#[reflect(Default)]
pub struct EventSystem {
    /// Selected when the game starts, so that menus can be used without a mouse.
    #[reflect(@RequiredComponent(RECT_TRANSFORM))]
    pub first_selected: ObjectReference,
    /// Whether keyboard and gamepad can move the selection, submit and cancel.
    pub send_navigation_events: bool,
    /// Whether a direction selects something when nothing is selected. For menus; in other
    /// parts of a game, the controls for moving would also select buttons.
    pub select_automatically: bool,
    /// Its map `UI` decides which controls do that. Without one, those of the engine do.
    pub actions: InputActionsReference,
}

impl Default for EventSystem {
    fn default() -> Self {
        Self {
            first_selected: ObjectReference::default(),
            send_navigation_events: true,
            select_automatically: false,
            actions: InputActionsReference::default(),
        }
    }
}

/// Which scripts a [`PlayerInput`] calls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(Default)]
pub enum NotificationBehavior {
    /// Those of the same object.
    #[default]
    SendMessages,
    /// Those of the same object and everything below it.
    BroadcastMessages,
}

/// Calls methods of scripts for actions, for example `OnJump` for the action `Jump`.
#[derive(Component, Clone, Debug, Default, PartialEq, Reflect)]
#[reflect(Default)]
pub struct PlayerInput {
    pub actions: InputActionsReference,
    /// The map of actions that is used first. Empty for the first one of the file.
    pub default_map: String,
    pub notification_behavior: NotificationBehavior,
}
