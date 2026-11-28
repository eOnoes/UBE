use crate::{Component, Entity, Scene, SceneDataError, SceneMutationError};
use serde::{Deserialize, Serialize};
use std::any::TypeId;

/// Authored light colors are linear RGB. A directional or spot entity shines down local -Z.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SceneLight {
    Directional {
        color: [f32; 3],
        intensity: f32,
    },
    Point {
        color: [f32; 3],
        intensity: f32,
        range: f32,
    },
    Spot {
        color: [f32; 3],
        intensity: f32,
        range: f32,
        inner_degrees: f32,
        outer_degrees: f32,
        /// Interpret the entity hierarchy as a mount in camera-local space.
        #[serde(default)]
        camera_relative: bool,
    },
    Environment {
        sky: [f32; 3],
        ground: [f32; 3],
        fog_color: [f32; 3],
        fog_density: f32,
        height_falloff: f32,
    },
}
impl Component for SceneLight {
    const TYPE_NAME: &'static str = "engine.light.v1";
}
impl SceneLight {
    pub fn validate(&self) -> Result<(), String> {
        let bounded = |v: f32, max: f32| (0.0..=max).contains(&v);
        let rgb = |v: [f32; 3]| v.into_iter().all(|c| bounded(c, 1.));
        let (color, intensity) = match *self {
            Self::Directional { color, intensity } => (color, intensity),
            Self::Point {
                color,
                intensity,
                range,
            }
            | Self::Spot {
                color,
                intensity,
                range,
                ..
            } => {
                if !(0.001..=100_000.).contains(&range) {
                    return Err("light range must be 0.001..100000 metres".into());
                }
                if let Self::Spot {
                    inner_degrees,
                    outer_degrees,
                    ..
                } = *self
                    && !(bounded(inner_degrees, 89.)
                        && bounded(outer_degrees, 89.)
                        && inner_degrees < outer_degrees)
                {
                    return Err(
                        "spot half angles must satisfy 0 <= inner < outer <= 89 degrees".into(),
                    );
                }
                (color, intensity)
            }
            Self::Environment {
                sky,
                ground,
                fog_color,
                fog_density,
                height_falloff,
            } => {
                if ![sky, ground, fog_color].into_iter().all(rgb)
                    || !bounded(fog_density, 100.)
                    || !bounded(height_falloff, 100.)
                {
                    return Err("invalid hemisphere colors or fog settings".into());
                }
                return Ok(());
            }
        };
        if !rgb(color) || !bounded(intensity, 10000.) {
            return Err("invalid light color or intensity".into());
        }
        Ok(())
    }
}

impl Scene {
    pub fn light(&self, entity: Entity) -> Option<&SceneLight> {
        self.runtime_component(entity)
    }
    pub fn lights(&self) -> impl Iterator<Item = (Entity, &SceneLight)> {
        self.runtime_components
            .store::<SceneLight>()
            .into_iter()
            .flat_map(|s| {
                s.entities
                    .iter()
                    .filter_map(move |&e| s.get(e).map(|v| (e, v)))
            })
    }
    pub fn try_set_light(
        &mut self,
        entity: Entity,
        value: Option<SceneLight>,
    ) -> Result<(), SceneMutationError> {
        if !self.contains(entity) {
            return Err(SceneMutationError::MissingEntity);
        }
        if let Some(light) = value {
            light.validate().map_err(SceneDataError::Invalid)?;
            self.runtime_components
                .insert(entity, light)
                .map_err(|e| SceneDataError::Invalid(e.to_string()))?;
        } else {
            self.runtime_components
                .remove_type(TypeId::of::<SceneLight>(), entity);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Transform;
    #[test]
    fn lights_validate_before_mutation_and_when_loading_a_document() {
        let lamp = SceneLight::Spot {
            color: [1., 0.5, 0.25],
            intensity: 6.,
            range: 20.,
            inner_degrees: 7.,
            outer_degrees: 24.,
            camera_relative: true,
        };
        let mut scene = Scene::new();
        let entity = scene.spawn(Transform::default());
        scene.try_set_light(entity, Some(lamp)).unwrap();
        for bad in [
            SceneLight::Point {
                color: [1.; 3],
                intensity: f32::NAN,
                range: 2.,
            },
            SceneLight::Point {
                color: [1.; 3],
                intensity: 1.,
                range: 0.,
            },
            SceneLight::Directional {
                color: [2.; 3],
                intensity: 1.,
            },
            SceneLight::Spot {
                color: [1.; 3],
                intensity: 1.,
                range: 2.,
                inner_degrees: 45.,
                outer_degrees: 15.,
                camera_relative: false,
            },
        ] {
            assert!(scene.try_set_light(entity, Some(bad)).is_err());
            assert_eq!(scene.light(entity), Some(&lamp));
        }
        let mut doc = scene.to_document().unwrap();
        let restored = Scene::from_document(&doc).unwrap();
        assert_eq!(restored.lights().next().unwrap().1, &lamp);
        let record = doc.entities[0]
            .components
            .iter_mut()
            .find(|c| c.type_name == SceneLight::TYPE_NAME)
            .unwrap();
        record.value["range"] = serde_json::json!(-1.);
        assert!(Scene::from_document(&doc).is_err());
        scene.despawn(entity);
        assert!(scene.try_set_light(entity, Some(lamp)).is_err());
        assert_eq!(scene.lights().count(), 0);
    }
}
