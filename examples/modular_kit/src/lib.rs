//! Sample-owned door behavior; the engine only supplies poses, input and collision.
use engine::{Entity, ModelPose, Scene, Transform};

pub const TOGGLE_DOORS: &str = "kit.toggle_doors";
pub const SCENE_PATH: &str = "scenes/modular-kit.scene.json";

#[derive(Default)]
pub struct KitDoors {
    pairs: Vec<(Entity, Entity)>,
    open: bool,
    error: Option<String>,
}
impl KitDoors {
    /// The fixture's only non-collider child of each building is its door hinge.
    /// Discover by relationships, so save/reload can reorder or regenerate handles.
    pub fn bind(scene: &Scene) -> Result<Self, String> {
        let mut pairs = Vec::new();
        let entities = scene.entities();
        for root in entities.iter().copied().filter(|e| {
            scene.model(*e).is_some_and(|m| {
                matches!(
                    m.as_str(),
                    "models/ModularBuilding.glb" | "models/ModularBuilding.ubem"
                )
            })
        }) {
            let hinges: Vec<_> = entities
                .iter()
                .copied()
                .filter(|e| {
                    scene.parent(*e) == Some(root)
                        && scene.collider(*e).is_none()
                        && scene.model(*e).is_none()
                })
                .collect();
            let [hinge] = hinges.as_slice() else {
                return Err("Each kit building needs exactly one non-rendered hinge child".into());
            };
            pairs.push((root, *hinge));
        }
        if pairs.len() != 2 {
            return Err("The kit walkthrough expects two buildings".into());
        }
        Ok(Self {
            pairs,
            ..Default::default()
        })
    }

    pub fn set_open(&mut self, scene: &mut Scene, open: bool) -> Result<(), String> {
        if self.pairs.len() != 2 {
            return Err("Rebind the two kit doors before toggling".into());
        }
        let angle = if open {
            -std::f32::consts::FRAC_PI_2
        } else {
            0.
        };
        let (s, c) = angle.sin_cos();
        let mut pose = ModelPose::new();
        pose.set_local(
            "door_hinge",
            [
                [c, 0., -s, 0.],
                [0., 1., 0., 0.],
                [s, 0., c, 0.],
                [-0.55, 0.05, 0., 1.],
            ],
        )
        .map_err(|e| e.to_string())?;
        // Check all retained handles before changing either visual or collision state.
        if self
            .pairs
            .iter()
            .any(|(r, h)| !scene.contains(*r) || !scene.contains(*h))
        {
            return Err("The kit scene changed; rebind its door handles".into());
        }
        for (root, hinge) in &self.pairs {
            scene
                .try_set_model_pose(*root, pose.clone())
                .map_err(|e| e.to_string())?;
            scene
                .try_set_local_transform(
                    *hinge,
                    Transform::default()
                        .with_translation([-0.55, 0.05, 3.])
                        .with_rotation_y(angle),
                )
                .map_err(|e| e.to_string())?;
        }
        self.open = open;
        Ok(())
    }
}
impl engine::GamePlugin for KitDoors {
    fn fixed_update_with_actions(
        &mut self,
        scene: &mut Scene,
        _elapsed: std::time::Duration,
        _player: engine::PlayerSnapshot,
        actions: &engine::ActionState,
    ) -> engine::GameFeedback {
        if actions.just_pressed(TOGGLE_DOORS) {
            self.error = self.set_open(scene, !self.open).err();
        }
        engine::GameFeedback::default()
    }
    fn on_scene_replaced(&mut self, scene: &mut Scene) {
        match Self::bind(scene) {
            Ok(mut doors) => {
                // Restore both visual/collider versions to one known state after reload.
                doors.error = doors.set_open(scene, false).err();
                *self = doors;
            }
            Err(error) => {
                self.pairs.clear();
                self.error = Some(error);
            }
        }
    }
    fn hud(&self) -> engine::HudModel {
        engine::HudModel {
            panels: vec![engine::HudPanel {
                title: "UBE modular building kit".into(),
                lines: vec![
                    "Two shells • shared floors, walls, frames and glass".into(),
                    "WASD move | hold RMB look | V camera | E toggle doors".into(),
                    "Upper storeys demonstrate assembly; stairs come later.".into(),
                    self.error.clone().unwrap_or_else(|| {
                        if self.open {
                            "Doors open"
                        } else {
                            "Doors closed"
                        }
                        .into()
                    }),
                ],
                ..Default::default()
            }],
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Scene {
        engine::load_scene(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/scenes/modular-kit.scene.json"
        ))
        .unwrap()
    }
    #[test]
    fn door_pose_and_collision_follow_the_same_hinge_across_reload() {
        let mut scene = fixture();
        let mut doors = KitDoors::bind(&scene).unwrap();
        doors.set_open(&mut scene, true).unwrap();
        for (root, hinge) in &doors.pairs {
            assert_eq!(scene.model_pose(*root).unwrap().edits().len(), 1);
            let hinge_matrix = scene.world_matrix(*hinge).unwrap();
            let model = engine::load_static_gltf(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../assets/models/ModularBuilding.glb"
            ))
            .unwrap();
            let pose = model
                .graph
                .resolve_pose(scene.model_pose(*root).unwrap())
                .unwrap();
            let node = model.graph.node_named("door_hinge").unwrap();
            let local = model.graph.posed_node_world(&pose, node).unwrap();
            let base = scene.local_transform(*root).unwrap().translation;
            for i in 0..4 {
                for j in 0..4 {
                    let expected = local[i][j] + if i == 3 && j < 3 { base[j] } else { 0. };
                    assert!((hinge_matrix[i][j] - expected).abs() < 1e-5);
                }
            }
        }
        let document = scene.to_document().unwrap();
        let mut reordered = document.clone();
        reordered.entities.reverse();
        let mut loaded = Scene::from_document(&reordered).unwrap();
        let mut rebound = KitDoors::bind(&loaded).unwrap();
        rebound.set_open(&mut loaded, false).unwrap();
        assert_eq!(rebound.pairs.len(), 2);
        let (root, hinge) = rebound.pairs[0];
        loaded.despawn(hinge);
        let old_pose = loaded.model_pose(root).cloned();
        assert!(rebound.set_open(&mut loaded, true).is_err());
        assert_eq!(loaded.model_pose(root).cloned(), old_pose);
    }
}
