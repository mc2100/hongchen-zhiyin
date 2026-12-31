//! Native ports of the two reference web widgets the floating lyrics bars are
//! modelled on, plus the state that turns the 24 real audio bands into an
//! ordered, smoothed spectrum.
//!
//! * [`jelly_frame`] is a pixel-exact CPU port of
//!   `chrislin95/jelly-progress-bar` (`shader.ts` + `springs.ts`): rounded
//!   vessel mask, spring-driven waterline with edge wobble, domain-warped fBM
//!   smoke advected from the waterline, Beer–Lambert absorption, a base
//!   gradient across the thickness, an asymmetric waterline glow and the
//!   squeeze pulse band. The reference evaluates it in WebGL; here the same
//!   arithmetic runs on a small RGBA buffer (a few thousand pixels) that is
//!   handed to GPUI as a texture, so the overlay stays a single GPU-composited
//!   window with no extra render surface.
//! * [`RhythmState`] smooths the frequency bands (fast attack, slow release)
//!   and holds peak caps, in the spirit of audioMotion-analyzer's peak-hold
//!   meters. Bands are always ordered low → high, never shuffled or mirrored
//!   by index, so the lowest pitch sits at the start of the strip and the
//!   highest at the end.
//!
//! Both states live in thread-local slots owned by the UI thread; they hold at
//! most one small image (~20–40 KB) per bar and one vector per rhythm strip.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use gpui_kit::*;

/// Number of measured audio bands (`jiyin_player::spectrum::BANDS`).
pub const BANDS: usize = 24;

// ───────────────────────────── Jelly progress bar ─────────────────────────────

/// Three-stop palette sampled by the jelly shader: lighter base at the top of
/// the virtual bar, darker base at the bottom, and the waterline glow colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JellyColors {
    pub top: [f32; 3],
    pub bottom: [f32; 3],
    pub glow: [f32; 3],
}

impl JellyColors {
    /// The reference's shipped Molten Amber palette.
    pub const AMBER: JellyColors = JellyColors {
        top: [0.498, 0.235, 0.078],
        bottom: [0.294, 0.078, 0.027],
        glow: [1.0, 0.910, 0.635],
    };
    /// Cool silver gel, used when a neutral lyric colour is selected.
    pub const SILVER: JellyColors = JellyColors {
        top: [0.47, 0.55, 0.68],
        bottom: [0.20, 0.26, 0.38],
        glow: [0.88, 0.94, 1.0],
    };
}

/// Every tunable from `tuning.ts`, in reference units (px for the lengths,
/// unitless for the rest). [`Default`] reproduces the shipped defaults.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JellyTuning {
    pub edge_glow_thick: f32,
    pub edge_glow_bright: f32,
    pub edge_glow_left: f32,
    pub edge_glow_right: f32,
    pub edge_glow_spill: f32,
    pub jelly_bounce: f32,
    pub smoke_scale: f32,
    pub smoke_speed: f32,
    pub smoke_stir: f32,
    pub smoke_density: f32,
    pub light_falloff: f32,
    pub squeeze_amt: f32,
    pub base_bright: f32,
    pub corner_radius: f32,
    pub level_damp: f32,
    /// Noise octaves for the smoke texture (1..4). Fewer = chunkier + faster.
    pub octaves: u32,
    /// Render precision / pixel budget scale (0.2..1.0).
    pub quality: f32,
    /// Soft edge feather amount (0 = hard rectangle, 1 = very soft fade).
    pub feather: f32,
    /// Number of bubbles rising from the bottom of the liquid.
    pub bubbles: f32,
    /// Bubble size multiplier.
    pub bubble_size: f32,
    /// Multi-colour liquid hue cycling strength.
    pub hue_cycle: f32,
}

impl Default for JellyTuning {
    fn default() -> Self {
        Self {
            edge_glow_thick: 0.3,
            edge_glow_bright: 1.15,
            edge_glow_left: 9.0,
            edge_glow_right: 1.0,
            edge_glow_spill: 6.0,
            jelly_bounce: 0.3,
            // Big, readable blobs instead of fine noise (user feedback), and
            // cheaper to evaluate per pixel.
            smoke_scale: 0.15,
            smoke_speed: 0.75,
            smoke_stir: 1.8,
            smoke_density: 1.35,
            light_falloff: 1.0,
            squeeze_amt: 0.045,
            base_bright: 1.15,
            corner_radius: 14.0,
            level_damp: 0.7,
            octaves: 2,
            quality: 0.30,
            feather: 0.55,
            bubbles: 9.0,
            bubble_size: 1.0,
            hue_cycle: 1.0,
        }
    }
}

#[derive(Default)]
struct JellySim {
    initialized: bool,
    level: f32,
    edge_pos: f32,
    edge_vel: f32,
    squeeze: f32,
    squeeze_vel: f32,
    last: Option<Instant>,
}

#[derive(Clone, Copy, PartialEq)]
struct JellyKey {
    vertical: bool,
    span: u32,
    cross: u32,
    ratio: f32,
    edge: f32,
    vel: f32,
    squeeze: f32,
    time: f32,
    colors: JellyColors,
    tuning: JellyTuning,
    glow_boost: f32,
}

struct JellyImage {
    key: JellyKey,
    image: Arc<RenderImage>,
}

#[derive(Default)]
struct JellySlot {
    sim: JellySim,
    cached: Option<JellyImage>,
}

thread_local! {
    /// One slot per bar (`floating-progress`, `floating-volume`). Kept tiny:
    /// the springs plus the last rendered frame.
    static JELLY: RefCell<HashMap<&'static str, JellySlot>> = RefCell::new(HashMap::new());
    static RHYTHM: RefCell<RhythmState> = RefCell::new(RhythmState::default());
}

/// Advances the rhythm visualiser and returns `(levels, peaks)` for `n` bars.
pub fn rhythm_values(
    bands: [f32; BANDS],
    live_playing: bool,
    playing: bool,
    n: usize,
    intensity: f32,
    speed: f32,
    time: f32,
    energy: f32,
) -> (Vec<f32>, Vec<f32>) {
    RHYTHM.with(|state| {
        state.borrow_mut().step(
            bands, live_playing, playing, n, intensity, speed, time, energy,
        )
    })
}

/// Advances the jelly physics for `id` and returns the rendered frame for this
/// area. The returned image is cached until any input (including the physics
/// state) changes, so idle frames only clone an `Arc`.
#[allow(clippy::too_many_arguments)]
pub fn jelly_frame(
    id: &'static str,
    vertical: bool,
    area_w: f32,
    area_h: f32,
    ratio: f32,
    time: f32,
    animate: bool,
    playing: bool,
    glow_boost: f32,
    colors: JellyColors,
    tuning: JellyTuning,
) -> Option<Arc<RenderImage>> {
    let (span, cross) = if vertical {
        (area_h, area_w)
    } else {
        (area_w, area_h)
    };
    if span < 6.0 || cross < 4.0 {
        return None;
    }
    let ratio = ratio.clamp(0.0, 1.0);
    JELLY.with(|cell| {
        let mut map = cell.borrow_mut();
        let slot = map.entry(id).or_default();
        slot.frame(
            vertical, span, cross, ratio, time, animate, playing, glow_boost, colors, tuning,
        )
    })
}

impl JellySlot {
    #[allow(clippy::too_many_arguments)]
    fn frame(
        &mut self,
        vertical: bool,
        span: f32,
        cross: f32,
        ratio: f32,
        time: f32,
        animate: bool,
        playing: bool,
        glow_boost: f32,
        colors: JellyColors,
        tuning: JellyTuning,
    ) -> Option<Arc<RenderImage>> {
        let sim = &mut self.sim;
        let now = Instant::now();
        if !sim.initialized {
            sim.initialized = true;
            sim.level = ratio;
            sim.edge_pos = (ratio * span).clamp(2.0, (span - 2.0).max(2.0));
            sim.edge_vel = 0.0;
            sim.squeeze = 0.0;
            sim.squeeze_vel = 0.0;
            sim.last = Some(now);
        }
        let target = ratio;
        if !animate {
            // Reference `reduceMotion`: snap, no wobble, no smoke churn.
            sim.level = target;
            sim.edge_pos = (target * span).clamp(2.0, (span - 2.0).max(2.0));
            sim.edge_vel = 0.0;
            sim.squeeze = 0.0;
            sim.squeeze_vel = 0.0;
            sim.last = Some(now);
        } else {
            let dt = sim
                .last
                .map(|t| now.duration_since(t).as_secs_f32())
                .unwrap_or(0.0)
                .clamp(0.0, 0.05);
            sim.last = Some(now);
            if dt > 0.0 && span > 8.0 {
                let steps = ((dt / (1.0 / 120.0)).ceil() as usize).max(1);
                let h = dt / steps as f32;
                for _ in 0..steps {
                    sim.level = ease_level(sim.level, target, h, tuning.level_damp);
                    let (pos, vel) = step_jelly(
                        sim.edge_pos,
                        sim.edge_vel,
                        sim.level * span,
                        h,
                        tuning.jelly_bounce,
                        2.0,
                        span - 2.0,
                    );
                    sim.edge_pos = pos;
                    sim.edge_vel = vel;
                    let (sp, sv) = step_squeeze(sim.squeeze, sim.squeeze_vel, sim.edge_vel, h, tuning.squeeze_amt);
                    sim.squeeze = sp;
                    sim.squeeze_vel = sv;
                }
            }
        }

        // Ambient animation is quantised to 24 fps: the liquid reads as smooth
        // at a third of the redraw cost, and a settled bar reuses its frame.
        let ambient = if animate {
            if playing { time.max(0.0) } else { 1.5 }
        } else {
            0.0
        };
        let time_q = (ambient * 20.0).floor() / 20.0;
        let key = JellyKey {
            vertical,
            span: span.to_bits(),
            cross: cross.to_bits(),
            ratio: q(ratio, 256.0),
            edge: q(sim.edge_pos, 16.0),
            vel: q(sim.edge_vel, 8.0),
            squeeze: q(sim.squeeze, 64.0),
            time: time_q,
            colors,
            tuning,
            glow_boost: q(glow_boost, 16.0),
        };
        if let Some(cached) = &self.cached {
            if cached.key == key {
                return Some(cached.image.clone());
            }
        }
        let image = render_jelly(
            vertical,
            span,
            cross,
            sim.edge_pos,
            sim.edge_vel,
            sim.squeeze,
            time_q,
            glow_boost,
            colors,
            tuning,
        )?;
        let image = Arc::new(image);
        self.cached = Some(JellyImage {
            key,
            image: image.clone(),
        });
        Some(image)
    }
}

fn q(v: f32, scale: f32) -> f32 {
    (v * scale).round() / scale
}

// ── reference spring math (springs.ts) ──

pub fn ease_level(current: f32, target: f32, dt: f32, damp: f32) -> f32 {
    let rate = -60.0 * (1.0 - 0.055 * damp.clamp(0.0, 1.0)).ln();
    let k = 1.0 - (-rate * dt).exp();
    let next = current + (target - current) * k;
    if (target - next).abs() < 0.0005 {
        target
    } else {
        next
    }
}

pub fn step_jelly(pos: f32, vel: f32, target: f32, dt: f32, bounce: f32, min: f32, max: f32) -> (f32, f32) {
    let ks = 80.0 + 240.0 * bounce;
    let kd = 9.0 - 4.0 * bounce;
    let acc = ks * (target - pos) - kd * vel;
    let vel = vel + acc * dt;
    let pos = pos + vel * dt;
    if pos < min {
        (min, 0.0)
    } else if pos > max {
        (max, 0.0)
    } else {
        (pos, vel)
    }
}

pub fn step_squeeze(pos: f32, vel: f32, edge_vel: f32, dt: f32, amount: f32) -> (f32, f32) {
    let target = (edge_vel * amount).clamp(-1.0, 1.0);
    let acc = (target - pos) * 4.0 - vel * 2.5;
    let vel = vel + acc * dt;
    let pos = pos + vel * dt;
    (pos, vel)
}

// ── reference fragment shader (shader.ts), evaluated per pixel ──

#[inline]
fn fract(v: f32) -> f32 {
    v - v.floor()
}

#[inline]
fn hash21(px: f32, py: f32) -> f32 {
    let x = fract(px * 123.34);
    let y = fract(py * 456.21);
    let d = x * (x + 45.32) + y * (y + 45.32);
    let (x, y) = (x + d, y + d);
    fract(x * y)
}

#[inline]
fn noise21(px: f32, py: f32) -> f32 {
    let ix = px.floor();
    let iy = py.floor();
    let fx = px - ix;
    let fy = py - iy;
    let ux = fx * fx * (3.0 - 2.0 * fx);
    let uy = fy * fy * (3.0 - 2.0 * fy);
    let a = hash21(ix, iy);
    let b = hash21(ix + 1.0, iy);
    let c = hash21(ix, iy + 1.0);
    let d = hash21(ix + 1.0, iy + 1.0);
    let ab = a + (b - a) * ux;
    let cd = c + (d - c) * ux;
    ab + (cd - ab) * uy
}

#[inline]
fn fbm21(mut px: f32, mut py: f32, octaves: u32) -> f32 {
    let oct = octaves.clamp(1, 4);
    let mut v = 0.0;
    let mut a = 0.5;
    let mut norm = 0.0;
    for _ in 0..oct {
        v += a * noise21(px, py);
        norm += a;
        // mat2(0.8, 0.6, -0.6, 0.8) * p * 2.0
        let rx = 0.8 * px - 0.6 * py;
        let ry = 0.6 * px + 0.8 * py;
        px = rx * 2.0;
        py = ry * 2.0;
        a *= 0.5;
    }
    v / norm.max(0.0001)
}

#[inline]
fn smoke_density(sx: f32, sy: f32, octaves: u32) -> f32 {
    let warp = fbm21(sx + 7.1, sy + 3.4, octaves);
    fbm21(sx + 1.8 * warp, sy + 1.8 * warp, octaves)
}

#[inline]
fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    if (e1 - e0).abs() < 1e-5 {
        return if x >= e1 { 1.0 } else { 0.0 };
    }
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// RGB (0..1) -> HSL (h in turns 0..1, s 0..1, l 0..1).
#[inline]
fn rgb_to_hsl(rgb: [f32; 3]) -> [f32; 3] {
    let (r, g, b) = (rgb[0].clamp(0.0, 1.0), rgb[1].clamp(0.0, 1.0), rgb[2].clamp(0.0, 1.0));
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) * 0.5;
    let d = max - min;
    if d < 1e-5 {
        return [0.0, 0.0, l];
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-4);
    let h = if (max - r).abs() < 1e-5 {
        ((g - b) / d).rem_euclid(6.0) / 6.0
    } else if (max - g).abs() < 1e-5 {
        ((b - r) / d + 2.0) / 6.0
    } else {
        ((r - g) / d + 4.0) / 6.0
    };
    [h.rem_euclid(1.0), s.clamp(0.0, 1.0), l.clamp(0.0, 1.0)]
}

#[inline]
fn hsl_to_rgb(h: f32, s: f32, l: f32) -> [f32; 3] {
    let h = h.rem_euclid(1.0) * 6.0;
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s.clamp(0.0, 1.0);
    let x = c * (1.0 - ((h % 2.0) - 1.0).abs());
    let (r, g, b) = match h as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c * 0.5;
    [(r + m).clamp(0.0, 1.0), (g + m).clamp(0.0, 1.0), (b + m).clamp(0.0, 1.0)]
}

#[allow(clippy::too_many_arguments)]
#[inline]
fn shade(
    vertical: bool,
    sx: f32,
    sy: f32,
    span: f32,
    cross: f32,
    edge_pos: f32,
    edge_vel: f32,
    squeeze: f32,
    time: f32,
    glow_boost: f32,
    colors: JellyColors,
    tn: &JellyTuning,
) -> [f32; 4] {
    // Soft rounded outline: signed distance to a rounded rectangle, then a
    // feather band that fades the liquid to fully transparent on all four
    // sides (no hard box, no hard rectangle edges).
    let r = tn.corner_radius.clamp(0.0, (span * 0.5).min(cross * 0.5));
    let px = sx - span * 0.5;
    let py = sy - cross * 0.5;
    let qx = px.abs() - (span * 0.5 - r);
    let qy = py.abs() - (cross * 0.5 - r);
    let outside = (qx.max(0.0) * qx.max(0.0) + qy.max(0.0) * qy.max(0.0)).sqrt();
    let sdf = outside + qx.max(qy).min(0.0) - r; // < 0 inside
    let edge_dist = -sdf;
    // 注意：所有透明区域都保留有效 RGB（只把 alpha 设为 0），这样双线性过滤和
    // 直通 alpha 混合不会把黑色 / 透明色带进羽化带，最外缘不会出现一条"线"。
    if edge_dist <= -0.5 {
        return [colors.glow[0], colors.glow[1], colors.glow[2], 0.0];
    }
    let feather_px = (tn.feather.clamp(0.0, 1.0) * cross.min(span) * 0.42).max(0.35);
    let mask = if edge_dist <= 0.0 { 0.0 } else { smoothstep(0.0, feather_px, edge_dist) };
    let cross_safe = cross.max(1.0);
    let w1 = std::f32::consts::TAU / cross_safe * 1.1;
    let w2 = std::f32::consts::TAU / cross_safe * 2.6;
    // Rolling liquid top: layered travelling waves, stronger with stir.
    let flow_t = time * (0.75 + 0.22 * tn.smoke_speed.clamp(0.0, 8.0));
    let roll = 1.4 + tn.smoke_stir.clamp(0.0, 14.0) * 0.32;
    let wobble = roll
        * (2.1 * (w1 * sy + flow_t * 1.15).sin()
            + 1.05 * (w2 * sy - flow_t * 1.85 + 1.3).sin()
            + 0.55 * (w1 * 1.7 * sy + flow_t * 2.65).sin());
    let edge = (edge_pos + wobble).clamp(0.5, (span - 1.0).max(1.0));
    let spill = tn.edge_glow_spill.max(0.0);
    if sx >= edge + spill {
        return [colors.glow[0], colors.glow[1], colors.glow[2], 0.0];
    }

    let d = sx - edge;
    let eg_w = ((if d < 0.0 { tn.edge_glow_left } else { tn.edge_glow_right }) * tn.edge_glow_thick).max(0.0001);
    let ratio = d / eg_w;
    let eg = (-(ratio * ratio)).exp();
    let sq = d / 45.0;
    let sqw = (-(sq * sq)).exp();
    let glow_k = eg * tn.edge_glow_bright * glow_boost + 1.2 * squeeze.max(0.0) * sqw;

    if sx < edge {
        let motion = (edge_vel.abs() / 80.0).clamp(0.0, 1.0);
        let t = (edge - sx).max(0.0) / edge.max(1.0);
        let mut spx = (sx - edge) * tn.smoke_scale;
        let mut spy = sy * tn.smoke_scale;
        spx += time * tn.smoke_speed;
        spy -= time * tn.smoke_speed * 0.5;
        spx += tn.smoke_stir * motion * 6.0 * (sy * tn.smoke_scale * 0.3 + time * 4.0).sin() * (0.5 + 0.5 * t);
        let lit = smoke_density(spx, spy, tn.octaves);
        let churn = tn.smoke_stir * motion * (-t * 5.0).exp();
        let dep = tn.smoke_density * t.powf(tn.light_falloff.max(0.05)) * (0.35 + 0.65 * lit)
            + churn * (0.25 + 0.75 * lit);
        let tr = (-dep).exp();
        let gy = (sy / cross_safe).clamp(0.0, 1.0);
        let up = 1.0 - gy;
        // Iridescent strand near the bottom/start: a low-cost flowing glow.
        let start_gl = (-sx / (cross * 0.55).max(1.0)).exp()
            * tn.edge_glow_bright
            * (0.35 + 0.65 * (time * 2.1 + sy * 0.12).sin().abs())
            * 0.42;
        let mut rgb = [0.0f32; 3];
        for k in 0..3 {
            let base = (colors.bottom[k] * (1.0 - up) + colors.top[k] * up) * tn.base_bright;
            rgb[k] = (base * tr + colors.glow[k] * (glow_k + start_gl)).clamp(0.0, 1.0);
        }
        // Rising bubbles (bottom -> top horizontally / along the bar vertically).
        let nb = tn.bubbles.round().clamp(0.0, 28.0) as i32;
        if nb > 0 {
            let mut bubble_light = 0.0_f32;
            for bi in 0..nb {
                let seed = (bi as f32 * 0.618_034 + 0.13).fract();
                let seed2 = (bi as f32 * 0.381_966 + 0.37).fract();
                let rise = 0.14 + 0.15 * seed2;
                let phase = (time * rise * (0.65 + 0.35 * tn.smoke_speed.clamp(0.0, 6.0)) + seed * 3.7).rem_euclid(1.0);
                let sway = 0.055 * (phase * std::f32::consts::TAU + seed * 9.0).sin();
                let (bx, by) = if vertical {
                    (edge * (0.05 + 0.86 * phase), cross * (0.15 + 0.70 * seed) + sway * cross)
                } else {
                    (edge * (0.07 + 0.82 * seed) + sway * edge, cross * (1.0 - 0.86 * phase))
                };
                let br = (cross * 0.17 * tn.bubble_size * (0.55 + 0.55 * seed2)).max(0.8);
                let dx = sx - bx;
                let dy = sy - by;
                let dd = (dx * dx + dy * dy) / (br * br);
                if dd < 1.25 {
                    let dn = dd.sqrt();
                    // Bright meniscus ring + top-left specular dot.
                    let ring = (-((dn - 0.80) / 0.17).powi(2)).exp() * 0.62;
                    let hd = ((sx - (bx - br * 0.30)).powi(2) + (sy - (by - br * 0.30)).powi(2)) / (br * br * 0.09);
                    let spec = (-hd).exp() * 0.72;
                    bubble_light += ring + spec;
                }
            }
            let bl = bubble_light.clamp(0.0, 0.85);
            for k in 0..3 {
                rgb[k] += (1.0 - rgb[k]) * bl * (0.55 + 0.45 * colors.glow[k]);
            }
        }
        // Multi-colour liquid: rotate the hue along the bar and over time so
        // several pastel liquid colours churn inside the same bar.
        if tn.hue_cycle > 0.001 {
            let hsl = rgb_to_hsl(rgb);
            let h = (hsl[0]
                + tn.hue_cycle * (0.085 * time + 0.42 * (sx / span.max(1.0)) + 0.26 * up))
                .rem_euclid(1.0);
            let s = (hsl[1] * 1.06).clamp(0.0, 1.0);
            let l = (hsl[2] + 0.05 * (0.5 + 0.5 * (time * 2.3 + sx * 0.07).sin())).clamp(0.0, 1.0);
            rgb = hsl_to_rgb(h, s, l);
        }
        [rgb[0], rgb[1], rgb[2], mask * 0.97]
    } else {
        // Glow spilling ahead of the waterline: straight-alpha glow that also
        // feathers softly to transparent at the rounded edges.
        let a = (glow_k.clamp(0.0, 1.0) * 0.85 + 0.15 * mask).clamp(0.0, 1.0) * mask;
        [colors.glow[0], colors.glow[1], colors.glow[2], a]
    }
}

/// Rasterises one jelly frame in display orientation. The shader is evaluated
/// at `(along, across)` in logical px, so the liquid geometry is identical to
/// the WebGL reference at any output resolution.
#[allow(clippy::too_many_arguments)]
fn render_jelly(
    vertical: bool,
    span: f32,
    cross: f32,
    edge_pos: f32,
    edge_vel: f32,
    squeeze: f32,
    time: f32,
    glow_boost: f32,
    colors: JellyColors,
    tuning: JellyTuning,
) -> Option<RenderImage> {
    // Low-resolution, chunky liquid: the smoke reads as big soft blobs and the
    // per-frame CPU cost stays tiny even while a bar is being dragged.
    let q = tuning.quality.clamp(0.08, 2.0);
    // 精度/细节参数直接映射到分辨率：0.30（旧默认）≈ 半分辨率柔和观感，
    // 1.0 = 逐像素原生分辨率（高清细节全部保留），>1 为超采样。
    let mut scale = if q <= 1.0 { 0.30 + 0.70 * q } else { q };
    let area = (span * cross).max(1.0);
    let max_px = 160_000.0;
    if area * scale * scale > max_px {
        scale = (max_px / area).sqrt();
    }
    let along_px = ((span * scale).round() as u32).max(2);
    let across_px = ((cross * scale).round() as u32).max(2);
    let (img_w, img_h) = if vertical {
        (across_px, along_px)
    } else {
        (along_px, across_px)
    };
    let mut buf = vec![0u8; (img_w * img_h * 4) as usize];
    for iy in 0..img_h {
        let fy = (iy as f32 + 0.5) / img_h as f32;
        for ix in 0..img_w {
            let fx = (ix as f32 + 0.5) / img_w as f32;
            let (sx, sy) = if vertical {
                // virtual x: along the bar, bottom (0) → top (span);
                // virtual y: across the thickness, left (0) → right (cross).
                ((1.0 - fy) * span, fx * cross)
            } else {
                // virtual x: left (0) → right (span);
                // virtual y: across the thickness, top (0) → bottom (cross).
                (fx * span, fy * cross)
            };
            let mut out = shade(
                vertical, sx, sy, span, cross, edge_pos, edge_vel, squeeze, time, glow_boost, colors, &tuning,
            );
            // 纹理最外圈 1.25 texel 内平滑压到 alpha=0（RGB 保持有效），
            // 双线性过滤后羽化带自然消失，不会出现外框线。
            let edge_t = ix.min(iy).min(img_w - 1 - ix).min(img_h - 1 - iy) as f32;
            out[3] *= smoothstep(0.0, 1.25, edge_t);
            let o = ((iy * img_w + ix) * 4) as usize;
            // GPUI's polychrome atlas is DXGI_FORMAT_B8G8R8A8_UNORM (straight
            // alpha): byte order B, G, R, A.
            buf[o] = (out[2] * 255.0 + 0.5) as u8;
            buf[o + 1] = (out[1] * 255.0 + 0.5) as u8;
            buf[o + 2] = (out[0] * 255.0 + 0.5) as u8;
            buf[o + 3] = (out[3] * 255.0 + 0.5) as u8;
        }
    }
    let rgba = image::RgbaImage::from_raw(img_w, img_h, buf)?;
    Some(RenderImage::new(vec![image::Frame::new(rgba)]))
}

impl std::fmt::Debug for JellyImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JellyImage").finish_non_exhaustive()
    }
}

// ───────────────────────────── Rhythm spectrum ─────────────────────────────

/// Smoothed spectrum and peak caps for the rhythm strip.
///
/// The real bands are already log-spaced from 40 Hz to 14 kHz, so placing band
/// 0 at the start of the strip and band 23 at the end gives a true pitch
/// order. `smooth` rises quickly and falls slowly; `peaks` holds briefly and
/// then drops, which is what makes equaliser bars feel like music rather than
/// a random bar chart.
#[derive(Default)]
pub struct RhythmState {
    smooth: Vec<f32>,
    peaks: Vec<f32>,
    hold: Vec<f32>,
    last: Option<Instant>,
}

impl RhythmState {
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        bands: [f32; BANDS],
        live_playing: bool,
        playing: bool,
        n: usize,
        intensity: f32,
        speed: f32,
        time: f32,
        energy: f32,
    ) -> (Vec<f32>, Vec<f32>) {
        let n = n.clamp(4, 96);
        let now = Instant::now();
        let dt = self
            .last
            .map(|t| now.duration_since(t).as_secs_f32())
            .unwrap_or(0.0)
            .clamp(0.0, 0.12);
        self.last = Some(now);
        let first = self.smooth.len() != n;
        if first {
            self.smooth = vec![0.0; n];
            self.peaks = vec![0.0; n];
            self.hold = vec![0.0; n];
        }
        // Light triangle smoothing across neighbouring bands lets the 24
        // measured bands flow into each other without visible steps, while
        // keeping each band's own level (no averaging across the spectrum).
        let mut raw = [0.0f32; BANDS];
        for k in 0..BANDS {
            let a = bands[(k + BANDS - 1) % BANDS];
            let b = bands[k];
            let c = bands[(k + 1) % BANDS];
            raw[k] = (0.25 * a + 0.5 * b + 0.25 * c).clamp(0.0, 1.0);
        }
        let intensity = intensity.clamp(0.2, 2.0);
        let speed = speed.clamp(0.2, 3.0);
        let idle_t = time * 0.9 * speed;
        let gain_live = 0.72 + 0.48 * intensity;
        let gain_idle = 0.55 + 0.45 * intensity;
        for j in 0..n {
            let u = if n > 1 { j as f32 / (n - 1) as f32 } else { 0.0 };
            let target = if live_playing {
                let x = u * (BANDS - 1) as f32;
                let k = (x.floor() as usize).min(BANDS - 2);
                let f = x - k as f32;
                let fs = f * f * (3.0 - 2.0 * f);
                let v = raw[k] + (raw[k + 1] - raw[k]) * fs;
                // Lift so strong bands reach the full strip while quiet
                // treble still stays visibly shorter.
                ((v * 0.96 + 0.02) * gain_live).clamp(0.0, 1.0)
            } else {
                // Resting shape: bass-weighted slope with two slow breathing
                // waves so a paused bar still looks like calm music, never a
                // row of identical bars.
                let slope = (-u * 2.1).exp();
                let breath = 0.5 + 0.5 * (idle_t * 1.25 + u * 5.2).sin();
                let ripple = 0.5 + 0.5 * (idle_t * 2.3 - u * 10.0).sin();
                let mut v = 0.07 + slope * (0.20 + 0.27 * breath * (0.55 + 0.45 * slope)) + 0.06 * ripple * slope;
                if playing {
                    let e = energy.clamp(0.0, 1.0);
                    v += 0.10 * (0.3 + 0.7 * e) * slope * (0.5 + 0.5 * (idle_t * 4.5 + u * 7.0).sin());
                }
                (v * gain_idle).clamp(0.0, 1.0)
            };
            if first || dt <= 0.0 {
                self.smooth[j] = target;
                self.peaks[j] = target;
                self.hold[j] = 0.0;
            } else {
                let cur = self.smooth[j];
                // Fast attack, slower musical release.
                let rate = if target > cur { 26.0 } else { 9.5 };
                let k = 1.0 - (-rate * dt).exp();
                let next = (cur + (target - cur) * k).clamp(0.0, 1.0);
                self.smooth[j] = next;
                if next >= self.peaks[j] {
                    self.peaks[j] = next;
                    self.hold[j] = 0.30;
                } else {
                    self.hold[j] = (self.hold[j] - dt).max(0.0);
                    if self.hold[j] <= 0.0 {
                        self.peaks[j] = (self.peaks[j] - dt * 0.85).max(next);
                    }
                }
            }
        }
        (self.smooth[..n].to_vec(), self.peaks[..n].to_vec())
    }
}