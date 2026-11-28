//! Shared, transactional world-to-local publication for physics and authoring.
use crate::{Entity, MAX_COORDINATE, Scene, SceneDataError, SceneMutationError, Transform};
use glam::{Mat4, Vec4};

fn invalid() -> SceneMutationError {
    SceneDataError::Invalid("world edit requires a finite affine matrix, bounded world position and a representable positive-scale local transform".into()).into()
}
impl Scene {
    /// Converts the requested world matrix through the current parent, validates
    /// the complete local TRS, then publishes once through the ordinary setter.
    /// Shear is accepted only if the resulting local transform represents it
    /// exactly within the existing TRS tolerance. Errors preserve scene data.
    /// This is ordinary movement; a teleport must also call `mark_teleported`.
    pub fn try_set_world_matrix(
        &mut self,
        entity: Entity,
        world: [[f32; 4]; 4],
    ) -> Result<(), SceneMutationError> {
        let local = self.local_transform_for_world_matrix(entity, world)?;
        if self.local_transform(entity) == Some(local) {
            return Ok(());
        }
        self.try_set_local_transform(entity, local)
    }

    /// Convert a proposed world transform without changing the scene. Publication
    /// through a transform setter also checks descendant physics constraints.
    pub fn local_transform_for_world_matrix(
        &self,
        entity: Entity,
        world: [[f32; 4]; 4],
    ) -> Result<Transform, SceneMutationError> {
        if !self.contains(entity) {
            return Err(SceneMutationError::MissingEntity);
        }
        let requested = Mat4::from_cols_array_2d(&world);
        if !requested.is_finite()
            || requested.row(3) != Vec4::W
            || requested.w_axis.truncate().abs().max_element() > MAX_COORDINATE
        {
            return Err(invalid());
        }
        let current_world = self.world_matrix(entity);
        if current_world == Some(world) {
            return self
                .local_transform(entity)
                .ok_or(SceneMutationError::MissingEntity);
        }
        let local = if let Some(parent) = self.parent(entity) {
            let parent = Mat4::from_cols_array_2d(&self.world_matrix(parent).ok_or_else(invalid)?);
            let determinant = parent.determinant();
            if !parent.is_finite() || !determinant.is_finite() || determinant <= 0. {
                return Err(invalid());
            }
            parent.inverse() * requested
        } else {
            requested
        };
        // A world translation leaves the local rotation and scale unchanged.
        // Decomposing the basis again can introduce drift on every editor nudge.
        if current_world.is_some_and(|current| current[..3] == world[..3]) {
            let translated = self
                .local_transform(entity)
                .ok_or(SceneMutationError::MissingEntity)?
                .with_translation(local.w_axis.truncate().to_array());
            translated.validate().map_err(|_| invalid())?;
            return Ok(translated);
        }
        Transform::from_trs_matrix(local).map_err(|_| invalid())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BoxCollider;
    fn close(actual: [[f32; 4]; 4], expected: Mat4) {
        for (a, b) in actual.into_iter().flatten().zip(expected.to_cols_array()) {
            assert!((a - b).abs() < 0.0001, "{a} != {b}");
        }
    }
    #[test]
    fn world_translation_preserves_authored_axes_under_a_nonuniform_parent() {
        let mut scene = Scene::new();
        let parent = scene.spawn(
            Transform::default()
                .with_rotation_y(0.4)
                .with_scale_xyz([1.25, 0.9, 1.5]),
        );
        let original = Transform::default()
            .with_rotation_y(-0.7)
            .with_scale_xyz([1.15, 0.7, 0.8]);
        let child = scene.spawn(original);
        scene.set_parent(child, Some(parent)).unwrap();
        for _ in 0..32 {
            let mut proposed = Mat4::from_cols_array_2d(&scene.world_matrix(child).unwrap());
            proposed.w_axis.x += 0.25;
            scene
                .try_set_world_matrix(child, proposed.to_cols_array_2d())
                .unwrap();
            close(scene.world_matrix(child).unwrap(), proposed);
            let local = scene.local_transform(child).unwrap();
            assert_eq!(local.rotation, original.rotation);
            assert_eq!(local.scale, original.scale);
        }
    }

    #[test]
    fn disjoint_edits_validate_every_subtree_before_dirtying_any_transform() {
        let mut scene = Scene::new();
        let a = scene.spawn(Transform::default());
        let b = scene.spawn(Transform::default());
        let c = scene.spawn(Transform::default());
        scene.set_parent(c, Some(a)).unwrap();
        let good = Transform::default().with_translation([3., 0., 0.]);
        let bad = Transform::default().with_scale_xyz([0., 1., 1.]);
        let before = scene.to_document().unwrap();
        scene.take_physics_changes();
        for group in [
            [(a, good), (b, bad)],
            [(a, good), (a, good)],
            [(c, good), (a, good)],
        ] {
            assert!(scene.try_set_disjoint_local_transforms(&group).is_err());
            assert_eq!(scene.to_document().unwrap(), before);
            assert!(scene.take_physics_changes().is_empty());
        }
        scene
            .try_set_disjoint_local_transforms(&[(a, good), (b, good)])
            .unwrap();
        assert_eq!(scene.local_transform(a), Some(good));
        assert_eq!(scene.local_transform(b), Some(good));
        assert_eq!(scene.local_transform(c), Some(Transform::default()));
        assert_eq!(scene.world_matrix(c).unwrap()[3][0], 3.);
    }
    #[test]
    fn descendant_sphere_rejects_an_otherwise_valid_second_root_without_publishing_the_first() {
        let mut scene = Scene::new();
        let a = scene.spawn(Transform::default());
        let b = scene.spawn(Transform::default());
        let sphere = scene.spawn(Transform::default());
        scene.set_parent(sphere, Some(b)).unwrap();
        scene
            .try_set_collider_shape(sphere, Some(crate::ColliderShape::Sphere { radius: 0.4 }))
            .unwrap();
        let before = scene.to_document().unwrap();
        scene.take_physics_changes();
        let result = scene.try_set_disjoint_local_transforms(&[
            (a, Transform::default().with_translation([2., 1., 3.])),
            (b, Transform::default().with_scale_xyz([2., 1., 1.])),
        ]);
        assert!(result.is_err());
        assert_eq!(scene.to_document().unwrap(), before);
        assert!(scene.take_physics_changes().is_empty());
    }
    #[test]
    fn parented_world_writeback_preserves_identity_and_dirties_only_the_changed_branch() {
        let mut scene = Scene::new();
        let parent = scene.spawn(
            Transform::default()
                .with_translation([3., 0., -4.])
                .with_rotation_y(0.7)
                .with_scale(2.),
        );
        let child = scene.spawn(Transform::default());
        scene.set_parent(child, Some(parent)).unwrap();
        let other = scene.spawn(Transform::default());
        for e in [child, other] {
            scene.set_collider(e, Some(BoxCollider::new([0.5; 3]).unwrap()));
        }
        let reference = scene.entity_ref(child).unwrap();
        scene.take_physics_changes();
        let requested = Transform::default()
            .with_translation([8., 1., 0.])
            .with_rotation_y(0.2)
            .with_scale(1.5)
            .matrix();
        scene
            .try_set_world_matrix(child, requested.to_cols_array_2d())
            .unwrap();
        close(scene.world_matrix(child).unwrap(), requested);
        assert_eq!(reference.resolved(&scene), Some(child));
        assert_eq!(
            scene.take_physics_changes().entities().collect::<Vec<_>>(),
            vec![child]
        );
        assert!(scene.take_teleported_entities().is_empty());
        let unchanged = scene.world_matrix(child).unwrap();
        scene.try_set_world_matrix(child, unchanged).unwrap();
        assert!(scene.take_physics_changes().is_empty());
        let restored = Scene::from_document(&scene.to_document().unwrap()).unwrap();
        close(
            restored
                .world_matrix(reference.resolved(&restored).unwrap())
                .unwrap(),
            requested,
        );
    }
    #[test]
    fn shear_invalid_affine_and_out_of_bounds_edits_reject_without_publication() {
        let mut scene = Scene::new();
        let parent = scene.spawn(Transform::default().with_scale_xyz([2., 1., 1.]));
        let child = scene.spawn(Transform::default());
        scene.set_parent(child, Some(parent)).unwrap();
        scene.set_collider(child, Some(BoxCollider::new([0.5; 3]).unwrap()));
        let before = scene.to_document().unwrap();
        scene.take_physics_changes();
        let mut projective = Mat4::IDENTITY.to_cols_array_2d();
        projective[0][3] = 0.01;
        let mut bad_w = Mat4::IDENTITY.to_cols_array_2d();
        bad_w[3] = [MAX_COORDINATE, 0., 0., 2.];
        let matrices = [
            Transform::default()
                .with_rotation_y(0.5)
                .matrix()
                .to_cols_array_2d(),
            projective,
            bad_w,
            Mat4::from_translation(glam::Vec3::new(f32::NAN, 0., 0.)).to_cols_array_2d(),
            Mat4::from_translation(glam::Vec3::new(MAX_COORDINATE + 1., 0., 0.)).to_cols_array_2d(),
            Mat4::from_scale(glam::Vec3::ZERO).to_cols_array_2d(),
        ];
        for matrix in matrices {
            assert!(scene.try_set_world_matrix(child, matrix).is_err());
            assert_eq!(scene.to_document().unwrap(), before);
            assert!(scene.take_physics_changes().is_empty());
            assert!(scene.take_teleported_entities().is_empty());
        }
        scene.despawn(child);
        assert_eq!(
            scene.try_set_world_matrix(child, Mat4::IDENTITY.to_cols_array_2d()),
            Err(SceneMutationError::MissingEntity)
        );
    }
    #[test]
    fn parent_conversion_validates_local_bounds_and_accepts_representable_world_shear() {
        let mut scene = Scene::new();
        let parent = scene.spawn(Transform::default().with_scale_xyz([0.001, 1., 1.]));
        let child = scene.spawn(Transform::default());
        scene.set_parent(child, Some(parent)).unwrap();
        let before = scene.to_document().unwrap();
        assert!(
            scene
                .try_set_world_matrix(
                    child,
                    Mat4::from_translation(glam::Vec3::new(10000., 0., 0.)).to_cols_array_2d()
                )
                .is_err()
        );
        assert_eq!(scene.to_document().unwrap(), before);
        // Nonuniform parents can produce world shear from perfectly valid local TRS.
        let local = Transform::default()
            .with_rotation_y(0.5)
            .with_translation([1., 2., 3.]);
        let world = Mat4::from_cols_array_2d(&scene.world_matrix(parent).unwrap()) * local.matrix();
        scene
            .try_set_world_matrix(child, world.to_cols_array_2d())
            .unwrap();
        close(scene.world_matrix(child).unwrap(), world);
    }
}
