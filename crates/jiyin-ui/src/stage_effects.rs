//! Mounted, heavy player-stage effect runtime.
//!
//! Off by default: when the listener has not switched the heavy stage on,
//! nothing in this module is started — no thread, no buffers, no timer. When
//! it is switched on the player stage mounts one worker thread that simulates
//! the effect layers (`background`, `ornament`, `lyrics` energy), publishes
//! immutable frames, and is joined and dropped the moment the stage is left
//! (unless the listener explicitly keeps it mounted in the background).
//!
//! The overlay reuses the same host with a layer mask: it asks for
//! `LYRICS | ORNAMENT` only, so the heavy background (the orbs) never reaches
//! the floating window.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Which layers a consumer wants from the shared effect frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct StageLayers(u8);

impl StageLayers {
    pub const BACKGROUND: StageLayers = StageLayers(1 << 0);
    pub const LYRICS: StageLayers = StageLayers(1 << 1);
    pub const ORNAMENT: StageLayers = StageLayers(1 << 2);
    pub const LYRICS_ORNAMENT: StageLayers = StageLayers(1 << 1 | 1 << 2);
    pub const ALL: StageLayers = StageLayers(1 << 0 | 1 << 1 | 1 << 2);

    pub const fn contains(self, other: StageLayers) -> bool {
        self.0 & other.0 == other.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StageStatus {
    /// The heavy stage is off or not mounted.
    Unmounted,
    /// The worker is starting up and the host has not signalled ready yet.
    Loading,
    /// Runtime ready, frames are being produced.
    Mounted,
    /// The host failed to start (reason is kept for the UI).
    Failed,
}

/// One soft light orb of the `background` layer. `x`/`y` are normalised to
/// the stage rect, `radius` is a fraction of its shorter side.
#[derive(Clone, Copy, Debug)]
pub struct Orb {
    pub x: f32,
    pub y: f32,
    pub radius: f32,
    /// Degrees added to the base accent hue.
    pub hue_offset: f32,
}

/// One drifting spark of the `ornament` layer. `x`/`y` normalised, `size` in
/// logical pixels, `alpha` 0..1.
#[derive(Clone, Copy, Debug)]
pub struct Particle {
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub alpha: f32,
    pub hue_offset: f32,
}

/// An immutable frame published by the runtime.
#[derive(Clone, Debug)]
pub struct StageFrame {
    pub version: u64,
    /// Seconds of simulated runtime time.
    pub time: f32,
    /// Decorative 0..1 beat energy of the `lyrics` layer.
    pub energy: f32,
    /// Fractional hue rotation in degrees.
    pub hue: f32,
    pub orbs: Vec<Orb>,
    pub particles: Vec<Particle>,
}

impl Default for StageFrame {
    fn default() -> Self {
        Self {
            version: 0,
            time: 0.0,
            energy: 0.0,
            hue: 0.0,
            orbs: Vec::new(),
            particles: Vec::new(),
        }
    }
}

impl StageFrame {
    /// A copy containing only the layers the consumer asked for: the floating
    /// overlay asks for `LYRICS | ORNAMENT`, which drops the `background`
    /// orbs while keeping the decorative sparks and the lyric energy.
    pub fn only(&self, layers: StageLayers) -> StageFrame {
        StageFrame {
            version: self.version,
            time: self.time,
            energy: if layers.contains(StageLayers::LYRICS) {
                self.energy
            } else {
                0.0
            },
            hue: if layers.contains(StageLayers::LYRICS) || layers.contains(StageLayers::ORNAMENT) {
                self.hue
            } else {
                0.0
            },
            orbs: if layers.contains(StageLayers::BACKGROUND) {
                self.orbs.clone()
            } else {
                Vec::new()
            },
            particles: if layers.contains(StageLayers::ORNAMENT) {
                self.particles.clone()
            } else {
                Vec::new()
            },
        }
    }
}

struct Control {
    status: StageStatus,
    error: String,
    ready: bool,
    /// Runtime keeps simulating at full rate while `active`; otherwise it
    /// sleeps and publishes nothing.
    active: bool,
    playing: bool,
    /// False when interface animations are reduced: energy is pinned to 0.
    motion: bool,
    fps: u32,
    seed: f32,
    base_hue: f32,
    hue_cycle: f32,
    frame: Arc<StageFrame>,
}

struct Shared {
    control: Mutex<Control>,
    stop: AtomicBool,
}

impl Shared {
    fn lock(&self) -> std::sync::MutexGuard<'_, Control> {
        match self.control.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }
}

struct Mounted {
    shared: Arc<Shared>,
    join: Option<JoinHandle<()>>,
    mounted_at: Instant,
}

/// Main-thread handle to the mounted heavy-stage runtime for this app.
#[derive(Default)]
pub struct StageHost {
    mounted: Option<Mounted>,
    /// Kept so the UI can report a failed mount until the next retry.
    failed: Option<String>,
    /// Layers the host was mounted for (the player stage asks for all three).
    layers: StageLayers,
}

const PARTICLE_COUNT: usize = 44;
const LOADING_GRACE: Duration = Duration::from_millis(240);

impl StageHost {
    /// Mounts, reconfigures, or unmounts the runtime. `want = None` joins the
    /// worker and drops every buffer it owned; off really means off.
    pub fn ensure(&mut self, want: Option<StageLayers>, fps: u32) {
        match want {
            None => {
                self.unmount();
                self.failed = None;
            }
            Some(layers) => {
                if let Some(mounted) = self.mounted.as_mut() {
                    mounted.layers_placeholder();
                    let mut ctl = mounted.shared.lock();
                    ctl.fps = fps.clamp(10, 60);
                    ctl.active = false;
                    return;
                }
                if self.layers != layers {
                    self.layers = layers;
                }
                self.failed = None;
                self.mount(layers, fps);
            }
        }
    }

    fn mount(&mut self, layers: StageLayers, fps: u32) {
        self.layers = layers;
        let shared = Arc::new(Shared {
            control: Mutex::new(Control {
                status: StageStatus::Loading,
                error: String::new(),
                ready: false,
                active: false,
                playing: false,
                motion: true,
                fps: fps.clamp(10, 60),
                seed: 1.0,
                base_hue: 280.0,
                hue_cycle: 0.0,
                frame: Arc::new(StageFrame::default()),
            }),
            stop: AtomicBool::new(false),
        });
        let worker_shared = shared.clone();
        let spawned = std::thread::Builder::new()
            .name("jiyin-heavy-stage".into())
            .spawn(move || runtime_loop(worker_shared));
        match spawned {
            Ok(join) => {
                self.mounted = Some(Mounted {
                    shared,
                    join: Some(join),
                    mounted_at: Instant::now(),
                });
            }
            Err(err) => {
                let mut ctl = shared.lock();
                ctl.status = StageStatus::Failed;
                ctl.error = err.to_string();
                self.failed = Some(err.to_string());
            }
        }
    }

    /// Joins the worker and drops the runtime, its buffers and its frames.
    pub fn unmount(&mut self) {
        if let Some(mut mounted) = self.mounted.take() {
            mounted.shared.stop.store(true, Ordering::Release);
            mounted.shared.lock().active = false;
            if let Some(join) = mounted.join.take() {
                let _ = join.join();
            }
            // `mounted.shared` is dropped here; the last `StageFrame` is
            // dropped with it (consumers only keep copies for one paint).
        }
        self.layers = StageLayers(0);
    }

    pub fn is_mounted(&self) -> bool {
        self.mounted.is_some()
    }

    /// True when the worker is ready and the ticker should paint its frames.
    pub fn is_rendering(&self) -> bool {
        self.status() == StageStatus::Mounted
    }

    pub fn status(&self) -> StageStatus {
        if let Some(mounted) = self.mounted.as_ref() {
            let ctl = mounted.shared.lock();
            if ctl.ready && mounted.mounted_at.elapsed() >= LOADING_GRACE {
                StageStatus::Mounted
            } else {
                StageStatus::Loading
            }
        } else if self.failed.is_some() {
            StageStatus::Failed
        } else {
            StageStatus::Unmounted
        }
    }

    #[allow(dead_code)] // 舞台错误信息读取，供失败状态展示复用
    pub fn error(&self) -> String {
        if let Some(mounted) = self.mounted.as_ref() {
            return mounted.shared.lock().error.clone();
        }
        self.failed.clone().unwrap_or_default()
    }

    /// Updates what the runtime should simulate. `active` is false when the
    /// window is hidden or the listener left the stage while keeping the
    /// runtime mounted in the background: it stops computing frames but keeps
    /// its buffers until the host is unmounted.
    #[allow(dead_code)] // 舞台运行参数下发，供舞台面板/暂停态复用
    pub fn configure(
        &self,
        active: bool,
        playing: bool,
        motion: bool,
        fps: u32,
        seed: f32,
        base_hue: f32,
        hue_cycle: f32,
    ) {
        let Some(mounted) = self.mounted.as_ref() else {
            return;
        };
        let mut ctl = mounted.shared.lock();
        ctl.active = active;
        ctl.playing = playing;
        ctl.motion = motion;
        ctl.fps = fps.clamp(10, 60);
        ctl.seed = seed;
        ctl.base_hue = base_hue;
        ctl.hue_cycle = hue_cycle;
    }

    #[allow(dead_code)] // 当前挂载层级掩码读取，供舞台 introspection 复用
    pub fn layers(&self) -> StageLayers {
        self.layers
    }

    /// Cloned frame filtered by the requested layer mask.
    pub fn frame_for(&self, layers: StageLayers) -> Option<StageFrame> {
        let mounted = self.mounted.as_ref()?;
        if self.status() != StageStatus::Mounted {
            return None;
        }
        let ctl = mounted.shared.lock();
        if !layers.contains(StageLayers::BACKGROUND)
            && !layers.contains(StageLayers::LYRICS)
            && !layers.contains(StageLayers::ORNAMENT)
        {
            return None;
        }
        Some(ctl.frame.only(layers))
    }

    pub fn version(&self) -> u64 {
        self.mounted
            .as_ref()
            .map(|m| m.shared.lock().frame.version)
            .unwrap_or(0)
    }
}

impl Drop for StageHost {
    fn drop(&mut self) {
        self.unmount();
    }
}

struct SimParticle {
    x: f32,
    y: f32,
    size: f32,
    alpha: f32,
    hue_offset: f32,
    phase: f32,
    speed: f32,
}

fn pseudo(seed: f32, n: f32) -> f32 {
    let x = (seed * 12.9898 + n * 78.233).sin() * 43758.547;
    x - x.floor()
}

fn runtime_loop(shared: Arc<Shared>) {
    // "Resource load" of the native runtime: build the procedural particle
    // field from the song seed. Real allocation work, then signal ready.
    let (seed, base_hue) = {
        let ctl = shared.lock();
        (ctl.seed, ctl.base_hue)
    };
    let mut particles: Vec<SimParticle> = (0..PARTICLE_COUNT)
        .map(|i| {
            let n = i as f32;
            SimParticle {
                x: pseudo(seed, n + 1.0),
                y: pseudo(seed, n + 31.0),
                size: 1.0 + pseudo(seed, n + 61.0) * 2.6,
                alpha: 0.25 + pseudo(seed, n + 91.0) * 0.65,
                hue_offset: (pseudo(seed, n + 121.0) - 0.5) * 130.0,
                phase: pseudo(seed, n + 151.0) * std::f32::consts::TAU,
                speed: 0.35 + pseudo(seed, n + 181.0) * 0.9,
            }
        })
        .collect();
    {
        let mut ctl = shared.lock();
        if ctl.status != StageStatus::Failed {
            ctl.ready = true;
            ctl.status = StageStatus::Loading;
        }
    }
    let mut time: f32 = 0.0;
    let mut version: u64 = 0;
    let mut seed_cur: f32 = seed;
    let mut last = Instant::now();
    let mut last_fps: u32 = 0;
    while !shared.stop.load(Ordering::Acquire) {
        let (active, playing, motion, fps, seed_now, hue_cycle) = {
            let ctl = shared.lock();
            (
                ctl.active,
                ctl.playing,
                ctl.motion,
                ctl.fps,
                ctl.seed,
                ctl.hue_cycle,
            )
        };
        if !active {
            // Background-kept or hidden: stop producing frames, sleep long.
            std::thread::sleep(Duration::from_millis(80));
            last = Instant::now();
            continue;
        }
        if fps != last_fps {
            last_fps = fps;
        }
        let target = if playing {
            Duration::from_millis((1000 / fps.max(10)) as u64)
        } else {
            // Paused: lower the frame rate to 8 fps for a quiet idle drift.
            Duration::from_millis(125)
        };
        let now = Instant::now();
        let dt = (now.duration_since(last).as_secs_f32()).min(0.12);
        last = now;
        if motion {
            time += if playing { dt } else { dt * 0.25 };
        }
        let energy = if playing && motion {
            let beat = (time * 2.05).fract();
            let kick = (1.0 - beat).powf(2.6);
            let swell = 0.5 + 0.5 * (time * 0.9).sin();
            (kick * (0.72 + 0.28 * swell)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        // Reseed the sparks smoothly when the song changed (no leak: same
        // fixed-size buffer is reused for every track).
        if (seed_now - seed_cur).abs() > 0.001 {
            seed_cur = seed_now;
            for (i, p) in particles.iter_mut().enumerate() {
                let n = i as f32;
                p.x = pseudo(seed_now, n + 1.0);
                p.y = pseudo(seed_now, n + 31.0);
                p.hue_offset = (pseudo(seed_now, n + 121.0) - 0.5) * 130.0;
            }
        }
        for p in particles.iter_mut() {
            p.y -= dt * (0.035 + 0.05 * p.speed) * if playing { 1.0 } else { 0.3 };
            p.x += dt * ((time * 0.25 + p.phase).sin()) * 0.012;
            if p.y < -0.04 {
                p.y = 1.04;
                p.x = (p.x + 0.37).fract();
            }
            p.x = p.x.clamp(-0.02, 1.02);
        }
        let orbs = vec![
            Orb {
                x: 0.30 + 0.20 * (time * 0.16 + 0.4).sin(),
                y: 0.36 + 0.16 * (time * 0.12 + 1.3).cos(),
                radius: 0.58 + 0.08 * (time * 0.21).sin(),
                hue_offset: 0.0,
            },
            Orb {
                x: 0.72 + 0.16 * (time * 0.13 + 2.1).sin(),
                y: 0.58 + 0.18 * (time * 0.10 + 0.7).cos(),
                radius: 0.50 + 0.10 * (time * 0.17 + 1.0).sin(),
                hue_offset: 55.0,
            },
            Orb {
                x: 0.50 + 0.24 * (time * 0.09 + 3.4).sin(),
                y: 0.78 + 0.12 * (time * 0.15 + 2.6).cos(),
                radius: 0.42 + 0.09 * (time * 0.19 + 2.0).sin(),
                hue_offset: -65.0,
            },
        ];
        let hue = base_hue + hue_cycle + time * 9.0;
        let frame = StageFrame {
            version: version + 1,
            time,
            energy,
            hue,
            orbs,
            particles: particles
                .iter()
                .map(|p| {
                    let twinkle = 0.55 + 0.45 * (time * (1.2 + p.speed) + p.phase).sin();
                    Particle {
                        x: p.x + 0.012 * (time * (0.5 + p.speed * 0.3) + p.phase).sin(),
                        y: p.y,
                        size: p.size,
                        alpha: (p.alpha * twinkle * (0.65 + 0.35 * energy)).clamp(0.0, 1.0),
                        hue_offset: p.hue_offset,
                    }
                })
                .collect::<Vec<_>>(),
        };
        version += 1;
        {
            let mut ctl = shared.lock();
            if ctl.status != StageStatus::Failed {
                ctl.frame = Arc::new(frame);
            }
        }
        let work = now.elapsed();
        if target > work {
            std::thread::sleep(target - work);
        }
    }
}

impl Mounted {
    /// No per-mount layer state is needed beyond `StageHost::layers`; this
    /// marker keeps the mount path explicit about the layer subscription.
    fn layers_placeholder(&self) {}
}