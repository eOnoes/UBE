use crate::{Component, Entity, Scene, SceneDataError, SceneMutationError};
use engine_core::audio::{DistanceRolloff, valid_distance_range, valid_voice_gain};
use serde::{Deserialize, Serialize};
use std::any::TypeId;

/// A named sound attached to this entity. The game chooses when to play it.
/// The sound name resolves through the game's registered clips or streams.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AudioEmitter {
    pub sound: String,
    pub gain: f32,
    pub min_distance: f32,
    pub max_distance: f32,
    pub rolloff: DistanceRolloff,
    pub spatial: bool,
}

impl AudioEmitter {
    pub fn new(sound: impl Into<String>) -> Self {
        Self {
            sound: sound.into(),
            gain: 1.0,
            min_distance: 1.0,
            max_distance: 40.0,
            rolloff: DistanceRolloff::Linear,
            spatial: true,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.sound.trim().is_empty() {
            return Err("an audio emitter needs a registered sound name".into());
        }
        if !valid_voice_gain(self.gain) {
            return Err("audio emitter gain must be finite in 0..=4".into());
        }
        if !valid_distance_range(self.min_distance, self.max_distance) {
            return Err("audio emitter distances require 0 < min < max <= 1e6".into());
        }
        Ok(())
    }
}

impl Component for AudioEmitter {
    const TYPE_NAME: &'static str = "engine.audio_emitter.v1";
}

impl Scene {
    pub fn audio_emitter(&self, entity: Entity) -> Option<&AudioEmitter> {
        self.runtime_component(entity)
    }

    pub fn try_set_audio_emitter(
        &mut self,
        entity: Entity,
        emitter: Option<AudioEmitter>,
    ) -> Result<(), SceneMutationError> {
        if !self.contains(entity) {
            return Err(SceneMutationError::MissingEntity);
        }
        if let Some(emitter) = emitter {
            emitter.validate().map_err(SceneDataError::Invalid)?;
            self.runtime_components
                .insert(entity, emitter)
                .map_err(|error| SceneDataError::Invalid(error.to_string()))?;
        } else {
            self.runtime_components
                .remove_type(TypeId::of::<AudioEmitter>(), entity);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Transform;

    #[test]
    fn authored_sound_survives_a_cold_restore_and_invalid_edits_are_atomic() {
        let mut scene = Scene::new();
        let entity = scene.spawn(Transform::default());
        let id = scene.persistent_id(entity).unwrap();
        let emitter = AudioEmitter {
            gain: 0.45,
            min_distance: 2.0,
            max_distance: 12.0,
            rolloff: DistanceRolloff::InverseSquare,
            spatial: false,
            ..AudioEmitter::new("roof fan")
        };
        scene
            .try_set_audio_emitter(entity, Some(emitter.clone()))
            .unwrap();
        let bytes = serde_json::to_vec(&scene.to_document().unwrap()).unwrap();
        let mut restored = Scene::from_document(&serde_json::from_slice(&bytes).unwrap()).unwrap();
        let target = restored.find_persistent(id).unwrap();
        assert_eq!(restored.audio_emitter(target), Some(&emitter));
        for bad in [
            AudioEmitter {
                gain: f32::NAN,
                ..emitter.clone()
            },
            AudioEmitter {
                min_distance: 0.,
                ..emitter.clone()
            },
            AudioEmitter {
                max_distance: emitter.min_distance,
                ..emitter.clone()
            },
            AudioEmitter {
                sound: " ".into(),
                ..emitter.clone()
            },
        ] {
            assert!(restored.try_set_audio_emitter(target, Some(bad)).is_err());
            assert_eq!(restored.audio_emitter(target), Some(&emitter));
        }
        let mut doc = restored.to_document().unwrap();
        let record = doc.entities[0]
            .components
            .iter_mut()
            .find(|r| r.type_name == AudioEmitter::TYPE_NAME)
            .unwrap();
        record.value["max_distance"] = serde_json::json!(-1);
        assert!(Scene::from_document(&doc).is_err());
        restored.try_set_audio_emitter(target, None).unwrap();
        assert!(restored.audio_emitter(target).is_none());
        restored.despawn(target);
        assert!(
            restored
                .try_set_audio_emitter(target, Some(emitter))
                .is_err()
        );
    }
}
