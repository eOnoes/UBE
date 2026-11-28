/// Application-selectable gameplay camera behavior.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum CameraMode {
    #[default]
    FirstPerson,
    ThirdPerson,
    TopDown,
}

impl CameraMode {
    /// Cycles in a stable order for the shared V-key control.
    pub fn next(self) -> Self {
        match self {
            Self::FirstPerson => Self::ThirdPerson,
            Self::ThirdPerson => Self::TopDown,
            Self::TopDown => Self::FirstPerson,
        }
    }
}

/// Resolve the selected body once per view. Inspection cameras have no owner.
pub(crate) fn subject_owner(
    scene: &engine_scene::Scene,
    physics: Option<&engine_physics::PhysicsWorld>,
) -> Option<engine_scene::Entity> {
    physics?.player_actor()?.resolved(scene)
}

pub(crate) fn mesh_coverage(
    scene: &engine_scene::Scene,
    mesh: engine_scene::Entity,
    owner: Option<engine_scene::Entity>,
    fade: f32,
) -> f32 {
    let Some(owner) = owner.filter(|_| fade > 0.) else {
        return 1.;
    };
    if !scene
        .animator(mesh)
        .is_some_and(|a| a.hide_in_owner_first_person)
    {
        return 1.;
    }
    let mut ancestor = Some(mesh);
    while let Some(entity) = ancestor {
        if entity == owner {
            return 1. - fade;
        }
        if scene.actor(entity).is_some() {
            break;
        }
        ancestor = scene.parent(entity);
    }
    1.
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_cycle_covers_every_gameplay_view_and_wraps() {
        let third = CameraMode::FirstPerson.next();
        let top_down = third.next();
        assert_eq!(third, CameraMode::ThirdPerson);
        assert_eq!(top_down, CameraMode::TopDown);
        assert_eq!(top_down.next(), CameraMode::FirstPerson);
    }
}
