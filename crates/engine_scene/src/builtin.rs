//! Engine-owned components share storage and borrowed read queries. Their
//! validated Scene setters own coupled state/physics changes and legacy IO.
use crate::{
    BoxCollider, Component, ComponentField, ComponentFieldKind, ComponentInspection,
    ComponentRegistry, MaterialReference, ModelPose, ModelReference,
};
use std::sync::Arc;

impl Component for ModelReference {
    const TYPE_NAME: &'static str = "engine.model.v1";
}
impl Component for MaterialReference {
    const TYPE_NAME: &'static str = "engine.material.v1";
}
impl Component for Arc<ModelPose> {
    const TYPE_NAME: &'static str = "engine.model_pose.v1";
}
impl Component for BoxCollider {
    const TYPE_NAME: &'static str = "engine.box_collider.v1";
}

fn inspection(label: &str, fields: &[&str]) -> ComponentInspection {
    ComponentInspection {
        label: label.into(),
        fields: fields
            .iter()
            .map(|name| ComponentField {
                name: (*name).into(),
                label: (*name).into(),
                kind: ComponentFieldKind::ReadOnly,
            })
            .collect(),
    }
}
pub(crate) fn register(registry: &mut ComponentRegistry) {
    registry.engine_persistent::<crate::AudioEmitter>(
        inspection(
            "Audio emitter",
            &[
                "sound",
                "gain",
                "min_distance",
                "max_distance",
                "rolloff",
                "spatial",
            ],
        ),
        crate::AudioEmitter::validate,
    );
    registry.engine_persistent::<crate::SceneLight>(
        inspection(
            "Scene light",
            &["kind", "color", "intensity", "range", "camera_relative"],
        ),
        crate::SceneLight::validate,
    );
    registry.engine_persistent::<crate::animator::AttachToJoint>(
        inspection("Joint attachment", &["entity", "joint", "offset"]),
        crate::animator::AttachToJoint::validate,
    );
    registry.engine_persistent::<crate::animator::Animator>(
        inspection(
            "Character animation",
            &["current", "fade", "queued", "layer", "root_motion"],
        ),
        crate::animator::Animator::validate,
    );
    registry.engine_persistent::<crate::NavWorldDefinition>(
        inspection(
            "Navigation world",
            &["profile", "enabled", "settings", "mask", "layers"],
        ),
        crate::NavWorldDefinition::validate,
    );
    registry.engine_persistent::<crate::NavAgent>(
        inspection(
            "Navigation agent",
            &[
                "profile",
                "goal",
                "speed",
                "arrival_radius",
                "separation_radius",
                "separation_strength",
                "repath_ticks",
            ],
        ),
        crate::NavAgent::validate,
    );
    registry.engine_persistent::<crate::NavObstacle>(
        inspection(
            "Navigation obstacle",
            &["center", "half_extents", "enabled", "layers"],
        ),
        crate::NavObstacle::validate,
    );
    registry.engine_persistent::<crate::ActorDefinition>(
        inspection("Actor", &["character", "mass", "push_impulse_limit"]),
        crate::ActorDefinition::validate,
    );
    registry.engine_persistent::<crate::ActorMotorState>(
        inspection("Actor motor", &["stance", "vertical_velocity", "grounded"]),
        crate::ActorMotorState::validate,
    );
    registry.engine_persistent::<crate::JointDefinition>(
        inspection(
            "Physics joint",
            &[
                "body_a",
                "body_b",
                "frame_a",
                "frame_b",
                "kind",
                "contacts_enabled",
            ],
        ),
        crate::JointDefinition::validate,
    );
    registry.engine_persistent::<crate::ColliderShape>(
        inspection(
            "Collider geometry",
            &["kind", "radius", "half_height", "half_extents", "source"],
        ),
        crate::ColliderShape::validate,
    );
    registry.engine_persistent::<crate::RigidBody>(
        inspection("Rigid body", &["kind", "mass"]),
        crate::RigidBody::validate,
    );
    registry.engine_persistent::<crate::BodyMotion>(
        inspection(
            "Body motion",
            &["linear_velocity", "angular_velocity", "sleeping"],
        ),
        crate::BodyMotion::validate,
    );
    registry.engine_persistent::<crate::CollisionProfile>(
        inspection("Collision profile", &["layers", "sensor"]),
        |_| Ok(()),
    );
    registry.engine_owned::<ModelReference>(inspection("Model", &["path", "id"]), |value| {
        ModelReference::new(value.as_str())
            .map(|_| ())
            .map_err(|error| error.to_string())
    });
    registry.engine_owned::<MaterialReference>(inspection("Material", &["path", "id"]), |value| {
        MaterialReference::new(value.as_str())
            .map(|_| ())
            .map_err(|error| error.to_string())
    });
    // ModelPose is immutable and its construction/deserialization validates edits.
    registry.engine_owned::<Arc<ModelPose>>(inspection("Model pose", &["edits"]), |_| Ok(()));
    registry.engine_owned::<BoxCollider>(inspection("Box collider", &["half_extents"]), |value| {
        BoxCollider::new(value.half_extents())
            .map(|_| ())
            .map_err(|error| error.to_string())
    });
}
