//! Measured input-driven traversal of the two file-backed halves of the street.
use super::*;
use std::path::PathBuf;

// Keep the streaming observer on the street, beyond the workers' destination lanes.
pub(super) const PLAYER_START: [f32; 3] = [-1.5, 1., 13.5];
const CELL_SIZE: f32 = 3.;

pub(super) fn prepare(
    source: &Path,
    output: &Path,
    scene: &mut Scene,
    roots: [Entity; 2],
) -> Result<(PathBuf, Route), String> {
    let assets = output.join("assets");
    for path in [
        MODEL,
        WORKER,
        "models/ModularBuilding.glb",
        "fonts/IBMPlexMono-Regular.ttf",
    ] {
        let target = assets.join(path);
        fs::create_dir_all(target.parent().unwrap()).map_err(string)?;
        for suffix in ["", ".meta"] {
            let file = format!("{path}{suffix}");
            fs::copy(source.join(&file), assets.join(&file)).map_err(|e| format!("{file}: {e}"))?;
        }
    }
    let markers = roots.map(|entity| scene.entity_ref(entity).expect("fresh district anchor"));
    let mut files = Vec::new();
    for (i, name) in ["west", "east"].into_iter().enumerate() {
        let root = markers[i].id();
        let cell = WorldCell {
            grid: [i as i32 - 1, (PLAYER_START[2] / CELL_SIZE).floor() as i32],
            root,
            scene: scene.unload_cell(root).map_err(string)?,
        };
        let (file, bytes) = cell
            .encode_file(format!("{name}.scene.json"))
            .map_err(string)?;
        fs::write(assets.join(&file.path), bytes).map_err(string)?;
        let meta = serde_json::json!({"id":format!("{:032x}", 0x901 + i),"importer":"scene","settings":{}});
        fs::write(assets.join(format!("{}.meta", file.path)), meta.to_string()).map_err(string)?;
        files.push(file);
    }
    scene
        .configure_world_cell_files(files, CELL_SIZE, 0, 1)
        .map_err(string)?;
    Ok((
        assets,
        Route {
            markers,
            leg: 0,
            previous: [true, false],
            transitions: Vec::new(),
            steady: Vec::new(),
        },
    ))
}

#[derive(Serialize)]
struct Transition {
    tick: u64,
    x: f32,
    west_east: [bool; 2],
    frame_ms: f64,
    update_and_load_ms: f64,
    render_and_wait_ms: f64,
    moving_workers: usize,
    street_lamps: [usize; 2],
}

pub(super) struct Route {
    markers: [EntityRef; 2],
    leg: u8,
    previous: [bool; 2],
    transitions: Vec<Transition>,
    steady: Vec<f64>,
}

impl Route {
    pub(super) fn presence(&self, host: &GameHost) -> [bool; 2] {
        self.markers
            .each_ref()
            .map(|entry| entry.resolved(host.scene()).is_some())
    }
    pub(super) fn start(&self, host: &mut GameHost) -> Result<(), String> {
        if self.presence(host) != [true, false] {
            return Err("expected only the western district at spawn".into());
        }
        lighting::verify_resident(host.scene(), [true, false])?;
        host.key(InputKey::D, true).map_err(|e| format!("{e:?}"))
    }
    pub(super) fn observe(
        &mut self,
        host: &mut GameHost,
        workers: &[EntityRef],
        update_and_load: Duration,
        render_and_wait: Duration,
    ) -> Result<(), String> {
        let frame_ms = (update_and_load + render_and_wait).as_secs_f64() * 1000.;
        let x = host.player().position[0];
        let present = self.presence(host);
        if self.previous != present {
            self.transitions.push(Transition {
                tick: host.completed_tick(),
                x,
                west_east: present,
                street_lamps: lighting::verify_resident(host.scene(), present)?,
                frame_ms,
                update_and_load_ms: update_and_load.as_secs_f64() * 1000.,
                render_and_wait_ms: render_and_wait.as_secs_f64() * 1000.,
                moving_workers: sample(host.scene(), workers)?
                    .iter()
                    .filter(|worker| worker.speed > 0.25)
                    .count(),
            });
            self.previous = present;
        } else {
            self.steady.push(frame_ms);
        }
        // A reversal requires the old district to have left memory as well as
        // the controller to have physically crossed the retention boundary.
        let keys = match self.leg {
            0 if x >= 3.2 && present == [false, true] => (InputKey::D, Some(InputKey::A)),
            1 if x <= -3.2 && present == [true, false] => (InputKey::A, Some(InputKey::D)),
            2 if x >= 0.2 && present == [true, true] => (InputKey::D, None),
            _ => return Ok(()),
        };
        host.key(keys.0, false).map_err(|e| format!("{e:?}"))?;
        if let Some(key) = keys.1 {
            host.key(key, true).map_err(|e| format!("{e:?}"))?;
        }
        self.leg += 1;
        Ok(())
    }
    pub(super) fn finished(&self) -> bool {
        self.leg == 3
            && self.transitions.iter().map(|t| t.west_east).eq([
                [true, true],
                [false, true],
                [true, true],
                [true, false],
                [true, true],
            ])
    }
    pub(super) fn within_transition_budget(&self) -> bool {
        self.finished() && self.transitions.iter().all(|t| t.frame_ms <= 50.)
    }
    pub(super) fn report(&self) -> serde_json::Value {
        let ms: Vec<_> = self.transitions.iter().map(|t| t.frame_ms).collect();
        serde_json::json!({"completed_legs":self.leg,"frames":self.transitions,
            "transition_frame": (!ms.is_empty()).then(||distribution(ms)),
            "steady_frame": (!self.steady.is_empty()).then(||distribution(self.steady.clone()))})
    }
}
