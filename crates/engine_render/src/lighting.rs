use crate::Camera;
use bytemuck::{Pod, Zeroable};
use engine_scene::{Entity, Scene, SceneLight};
use glam::{Mat4, Vec3};
use wgpu::util::DeviceExt;

pub const MAX_LOCAL_LIGHTS: usize = 64;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    toward_sun: [f32; 4],
    sunlight: [f32; 4],
    sky: [f32; 4],
    ground: [f32; 4],
    fog_density: [f32; 4],
    eye_falloff: [f32; 4],
    counts: [u32; 4],
}
impl Default for Globals {
    fn default() -> Self {
        Self {
            toward_sun: [0.4, 0.8, 0.6, 0.],
            sunlight: [0.75, 0.75, 0.75, 0.],
            sky: [0.25, 0.25, 0.25, 0.],
            ground: [0.25, 0.25, 0.25, 0.],
            fog_density: [0.; 4],
            eye_falloff: [0.; 4],
            counts: [0; 4],
        }
    }
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Local {
    position_range: [f32; 4],
    color: [f32; 4],
    forward_outer: [f32; 4],
    inner_spot: [f32; 4],
}

// Squared distance between unit directions. Unlike cosine it retains small angles near zero.
fn cone_chord_squared(degrees: f32) -> f32 {
    (2.0 * (degrees.to_radians() * 0.5).sin()).powi(2)
}

/// Resolved lighting for one camera. Equal-distance ties use persistent entity IDs.
#[derive(Default)]
pub struct SceneLighting {
    globals: Globals,
    locals: Vec<Local>,
}
impl SceneLighting {
    pub fn from_scene(scene: &Scene, camera: &Camera) -> Self {
        Self::with_transforms(scene, camera, |e| scene.world_matrix(e))
    }
    pub fn with_transforms(
        scene: &Scene,
        camera: &Camera,
        transform: impl Fn(Entity) -> Option<[[f32; 4]; 4]>,
    ) -> Self {
        let eye = Vec3::from(camera.position());
        let mut frame = Self::default();
        frame.globals.eye_falloff = eye.extend(0.).to_array();
        let mut sun_id = None;
        let mut environment_id = None;
        // A camera-mounted lamp has priority. Other local lights compete by distance.
        let mut selected: Vec<((bool, u32, u64), Local)> = Vec::new();
        for (entity, light) in scene.lights() {
            let Some(id) = scene.persistent_id(entity).map(|i| i.get()) else {
                continue;
            };
            if let SceneLight::Environment {
                sky,
                ground,
                fog_color,
                fog_density,
                height_falloff,
            } = *light
            {
                if environment_id.is_none_or(|old| id < old) {
                    environment_id = Some(id);
                    frame.globals.sky = Vec3::from(sky).extend(0.).to_array();
                    frame.globals.ground = Vec3::from(ground).extend(0.).to_array();
                    frame.globals.fog_density =
                        Vec3::from(fog_color).extend(fog_density).to_array();
                    frame.globals.eye_falloff[3] = height_falloff;
                }
                continue;
            }
            let Some(matrix) = transform(entity) else {
                continue;
            };
            let mut matrix = Mat4::from_cols_array_2d(&matrix);
            let mounted = matches!(
                light,
                SceneLight::Spot {
                    camera_relative: true,
                    ..
                }
            );
            if mounted {
                let Some(forward) = (Vec3::from(camera.target()) - eye).try_normalize() else {
                    continue;
                };
                let up = Vec3::from(camera.up());
                let Some(right) = forward.cross(up).try_normalize() else {
                    continue;
                };
                matrix = Mat4::from_cols(
                    right.extend(0.),
                    right.cross(forward).extend(0.),
                    (-forward).extend(0.),
                    eye.extend(1.),
                ) * matrix;
            }
            if !matrix.is_finite() {
                continue;
            }
            let axis = matrix.z_axis.truncate();
            let position = matrix.w_axis.truncate();
            let (color, intensity, range, outer, inner, forward) = match *light {
                SceneLight::Directional { color, intensity } => {
                    if sun_id.is_none_or(|old| id < old)
                        && let Some(dir) = axis.try_normalize()
                    {
                        sun_id = Some(id);
                        frame.globals.toward_sun = dir.extend(0.).to_array();
                        frame.globals.sunlight =
                            (Vec3::from(color) * intensity).extend(0.).to_array();
                    }
                    continue;
                }
                SceneLight::Point {
                    color,
                    intensity,
                    range,
                } => (color, intensity, range, -1., -1., Vec3::ZERO),
                SceneLight::Spot {
                    color,
                    intensity,
                    range,
                    inner_degrees,
                    outer_degrees,
                    ..
                } => {
                    let Some(forward) = (-axis).try_normalize() else {
                        continue;
                    };
                    (
                        color,
                        intensity,
                        range,
                        cone_chord_squared(outer_degrees),
                        cone_chord_squared(inner_degrees),
                        forward,
                    )
                }
                SceneLight::Environment { .. } => unreachable!(),
            };
            if intensity == 0. || color == [0.; 3] {
                continue;
            }
            let key = (!mounted, position.distance_squared(eye).to_bits(), id);
            let index = selected.partition_point(|(k, _)| *k < key);
            if index >= MAX_LOCAL_LIGHTS {
                continue;
            }
            if selected.len() == MAX_LOCAL_LIGHTS {
                selected.pop();
            }
            selected.insert(
                index,
                (
                    key,
                    Local {
                        position_range: position.extend(range).to_array(),
                        color: (Vec3::from(color) * intensity).extend(0.).to_array(),
                        forward_outer: forward.extend(outer).to_array(),
                        inner_spot: [inner, 0., 0., 0.],
                    },
                ),
            );
        }
        // Camera-relative lights sort first, then by distance and persistent ID.
        // Only the first live mount owns the single flashlight shadow map.
        frame.globals.counts[1] = u32::from(selected.first().is_some_and(|(key, _)| !key.0));
        frame.locals = selected.into_iter().map(|(_, l)| l).collect();
        frame.globals.counts[0] = frame.locals.len() as u32;
        frame
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Flashlight {
    pub position: Vec3,
    pub forward: Vec3,
    pub range: f32,
    pub outer_chord2: f32,
}
pub(crate) struct LightingBuffers {
    pub flashlight: std::cell::Cell<Option<Flashlight>>,
    pub sun: std::cell::Cell<[f32; 3]>,
    pub globals: wgpu::Buffer,
    pub locals: wgpu::Buffer,
}

impl LightingBuffers {
    pub fn new(device: &wgpu::Device) -> Self {
        Self {
            flashlight: std::cell::Cell::new(None),
            sun: std::cell::Cell::new(
                glam::Vec4::from(Globals::default().toward_sun)
                    .truncate()
                    .to_array(),
            ),
            globals: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Sun, ambient light and fog"),
                contents: bytemuck::bytes_of(&Globals::default()),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            }),
            locals: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Local point and spot lights"),
                size: (MAX_LOCAL_LIGHTS * size_of::<Local>()) as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
        }
    }
    pub fn upload(&self, queue: &wgpu::Queue, frame: &SceneLighting) {
        self.flashlight.set(
            frame
                .locals
                .first()
                .filter(|_| frame.globals.counts[1] == 1)
                .map(|l| Flashlight {
                    position: glam::Vec4::from(l.position_range).truncate(),
                    forward: glam::Vec4::from(l.forward_outer).truncate(),
                    range: l.position_range[3],
                    outer_chord2: l.forward_outer[3],
                }),
        );
        self.sun
            .set(if frame.globals.sunlight[..3].iter().any(|x| *x > 0.) {
                glam::Vec4::from(frame.globals.toward_sun)
                    .truncate()
                    .to_array()
            } else {
                [0.; 3]
            });
        queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(&frame.globals));
        if !frame.locals.is_empty() {
            queue.write_buffer(&self.locals, 0, bytemuck::cast_slice(&frame.locals));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine_scene::Transform;
    #[test]
    fn local_light_selection_is_bounded_stable_and_keeps_a_camera_mount() {
        let mut scene = Scene::new();
        for i in (1..=70).rev() {
            let e = scene.spawn(Transform::default().with_translation([0., 0., i as f32]));
            scene
                .try_set_light(
                    e,
                    Some(SceneLight::Point {
                        color: [1.; 3],
                        intensity: 1.,
                        range: 2.,
                    }),
                )
                .unwrap();
        }
        let parent = scene.spawn(Transform::default().with_translation([100., 0., 0.]));
        let lamp = scene.spawn(Transform::default().with_translation([0., 0., -1.]));
        scene.set_parent(lamp, Some(parent)).unwrap();
        scene
            .try_set_light(
                lamp,
                Some(SceneLight::Spot {
                    color: [1.; 3],
                    intensity: 1.,
                    range: 10.,
                    inner_degrees: 15.,
                    outer_degrees: 25.,
                    camera_relative: true,
                }),
            )
            .unwrap();
        let camera = Camera::new([0.; 3], [1., 0., 0.]);
        let capture = |scene: &Scene| {
            scene.update_world_transforms();
            let frame = SceneLighting::from_scene(scene, &camera);
            assert_eq!(frame.globals.counts[..2], [64, 1]);
            assert_eq!(frame.locals[0].position_range, [1., 0., 100., 10.]);
            assert_eq!(frame.locals[0].forward_outer[0], 1.);
            assert_eq!(frame.locals[63].position_range, [0., 0., 63., 2.]);
            bytemuck::cast_slice::<_, u8>(&frame.locals).to_vec()
        };
        let before = capture(&scene);
        let restored = Scene::from_document(&scene.to_document().unwrap()).unwrap();
        assert_eq!(before, capture(&restored));
    }
}
