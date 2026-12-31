//! Now Playing: the track large, its words or what plays next beside it, and
//! the controls under them, as `ui_nowplaying.go` draws it: the cover sails out
//! of the bar into a column on the left, the lyrics or the queue keep the room
//! beside it, and the tabs sit over both.

use crate::home;
use crate::i18n;
use crate::player_bar;
use crate::settings::{hv_get, Language, PlayerStyle, StageStyle};
use crate::stage_effects::{StageFrame, StageLayers, StageStatus};
use crate::{AppView, TOP_BAR_HEIGHT};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants};
use gpui_kit::component::input::Input;
use gpui_kit::component::menu::{
    ContextMenuExt, DropdownMenu, PopupMenu, PopupMenuItem,
};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use jiyin_lyrics::Line;
use jiyin_player::{Player, Repeat, Snapshot};
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// A white that shows as much as it should over Now Playing's dark ground.
fn white(alpha: f32) -> Hsla {
    Hsla::from(Rgba {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: alpha,
    })
}

/// The app's color, brought towards white as MyGo draws the accent it takes
/// from a cover.
fn lighten(color: Hsla, amount: f32) -> Hsla {
    let rgb = color.to_rgb();
    Hsla::from(Rgba {
        r: rgb.r + (1.0 - rgb.r) * amount,
        g: rgb.g + (1.0 - rgb.g) * amount,
        b: rgb.b + (1.0 - rgb.b) * amount,
        a: 1.0,
    })
}

/// How many rings make the glare under the pointer on the cover.
pub(crate) const GLARE_RINGS: usize = 12;

/// The rings that make the cover's glare under the pointer, from the outer
/// edge in: each one's radius and how much light it adds, as `glareShader`
/// in `ui_cover.go` draws a light with a bright core and a soft falloff.
pub(crate) fn glare_rings(
    size: f32,
    core: f32,
    sigma: f32,
    alpha: f32,
) -> [(f32, f32); GLARE_RINGS] {
    let mut rings = [(0.0, 0.0); GLARE_RINGS];
    let outer = (core + sigma * 2.4).min(size.max(core + 1.0));
    let mut prev = 0.0f32;
    for (i, ring) in rings.iter_mut().enumerate() {
        let f = 1.0 - i as f32 / (GLARE_RINGS as f32 - 1.0);
        let r = core + (outer - core) * f;
        let d = (r - core).max(0.0);
        let want = alpha * (-(d * d) / (2.0 * sigma * sigma)).exp();
        let step = ((want - prev) / (1.0 - prev).max(1e-3)).clamp(0.0, 1.0);
        *ring = (r, step);
        prev = want;
    }
    rings
}

/// Now Playing's backdrop for the fog experiment, as `settings.Fog` asks: the
/// cover's deep and rich colors wash the room, and soft blobs of its glow
/// drift up through them as the song plays, fading as they rise.
fn fog_backdrop(deep: Hsla, rich: Hsla, glow: Hsla, phase: f32) -> AnyElement {
    // The room fills a fixed size for these gradients to drift in; the
    // window is 1196x788 at its usual size, and the blobs are positioned by
    // ratio so any room works.
    let mut stack = div()
        .absolute()
        .top(px(0.))
        .left(px(0.))
        .size_full()
        .bg(linear_gradient(
            110.,
            linear_color_stop(Hsla { a: 0.88, ..deep }, 0.),
            linear_color_stop(Hsla { a: 0.55, ..rich }, 1.),
        ));
    for i in 0..7 {
        let seed = i as f32;
        let x = 0.5 + 0.44 * (phase * (0.09 + seed * 0.021) + seed * 1.7).sin();
        let rise = (phase * (0.045 + seed * 0.011) + seed * 0.37).rem_euclid(1.);
        let y = 1.08 - 1.02 * rise;
        let color = if i % 3 == 0 { glow } else { rich };
        let radius = (0.20 + 0.045 * (seed % 4.)) * (0.75 + 0.35 * rise);
        let fade = (1. - rise).powf(1.4);
        // Fractions of the window; the window is about 1.52 times as wide as
        // it is tall, so the same circle is that much taller in its height.
        let radius_w = 0.16 * (0.20 + 0.045 * (seed % 4.)) * (0.75 + 0.35 * rise) * 2.0;
        let radius_h = radius_w * 1.52;
        stack = stack.child(
            img(crate::sprites::fog(color))
                .absolute()
                .left(relative(x - radius_w))
                .top(relative(y - radius_h))
                .w(relative(radius_w * 2.0))
                .h(relative(radius_h * 2.0))
                .opacity((0.26 * fade).clamp(0.0, 1.0)),
        );
    }
    stack.into_any_element()
}

/// Resolves a custom image setting (http(s) URL, file:// URL or local path)
/// into something `artwork()` can fetch/cache.
fn playback_image_source(custom: &str, cover: Option<&str>) -> Option<String> {
    let custom = custom.trim();
    if !custom.is_empty() {
        if custom.starts_with("http://") || custom.starts_with("https://") || custom.starts_with("file://") {
            return Some(custom.to_string());
        }
        let path = std::path::Path::new(custom);
        if let Ok(url) = url::Url::from_file_path(path) {
            return Some(url.to_string());
        }
    }
    cover.filter(|url| !url.is_empty()).map(|url| url.to_string())
}

/// 在主体色基础上叠加明度 / 饱和度 / 色相偏差（设置里的偏差量）。
fn offset_hsl(color: Hsla, hue_deg: f32, sat_pct: f32, light_pct: f32) -> Hsla {
    Hsla {
        h: (color.h + hue_deg / 360.0).rem_euclid(1.0),
        s: (color.s * (1.0 + sat_pct / 100.0)).clamp(0.0, 1.0),
        l: (color.l + light_pct / 100.0 * 0.45).clamp(0.02, 0.96),
        a: color.a,
    }
}

fn backdrop_palette(
    settings: &crate::settings::Settings,
    image: Option<&str>,
) -> (Hsla, Hsla, Hsla) {
    use crate::settings::PlaybackBackgroundColor;
    let hue = settings.playback_bg_hue_offset;
    let sat = settings.playback_bg_sat_offset;
    let light = settings.playback_bg_light_offset;
    match settings.playback_bg_color {
        PlaybackBackgroundColor::Cover => {
            let (d, r, g) = cover_theme(image);
            (
                offset_hsl(d, hue, sat, light),
                offset_hsl(r, hue, sat, light),
                offset_hsl(g, hue, sat, light),
            )
        }
        PlaybackBackgroundColor::Complement => {
            let (d, r, g) = cover_theme(image);
            let rot = |c: Hsla| {
                offset_hsl(
                    Hsla {
                        h: (c.h + 0.5).rem_euclid(1.0),
                        ..c
                    },
                    hue,
                    sat,
                    light,
                )
            };
            (rot(d), rot(r), rot(g))
        }
        PlaybackBackgroundColor::Custom => {
            let [r, g, b, _] = crate::settings::parse_hex_rgba(&settings.playback_bg_custom_color)
                .unwrap_or([0, 0, 0, 255]);
            palette_from_rgb(r, g, b)
        }
    }
}

/// 周期缓动波：返回 -1..1（Elastic 会带轻微过冲）。
fn ease_wave(t: f32, easing: crate::settings::PlaybackMotionEasing) -> f32 {
    use crate::settings::PlaybackMotionEasing as E;
    match easing {
        E::Linear => {
            let p = (t / std::f32::consts::TAU).rem_euclid(1.0);
            1.0 - 4.0 * (p - 0.5).abs()
        }
        E::EaseInOut => -t.cos(),
        E::EaseOut => {
            let p = (t / std::f32::consts::TAU).rem_euclid(1.0);
            let tri = 1.0 - 4.0 * (p - 0.5).abs();
            tri.signum() * (1.0 - (1.0 - tri.abs()).powi(2))
        }
        E::Elastic => {
            let s = t.sin();
            let k = 1.0 + 0.30 * (2.0 * t).cos();
            (s * k).clamp(-1.25, 1.25)
        }
    }
}

/// Now Playing backdrop: cover-theme gradient, a frosted cover layer with
/// adjustable blur and opacity, tint overlay (cover / complement / custom),
/// and Ken Burns motion (zoom / pan / orbit / combined / randomised per song).
/// A custom image can replace the cover as the background source.
/// 播放页背景取图像素尺寸：
/// - 清晰度百分比是相对「封面原始最高分辨率」的比例（100% = 原图完整分辨率，80/50% 取原图对应百分比）；
/// - 同时不低于窗口实际需要的像素（方形封面铺满矩形视口并可能放大 1.35 倍，再除以模糊降采样倍数）；
/// - 也就是说窗口通常比原图大，但不会因为窗口小而强行拉满原图，本质仍按实际显示需要来。
fn backdrop_art_size(url: &str, base: f32, clarity: f32, blur_div: f32, min_size: f32) -> u32 {
    // 方形封面铺满视口并带缩放余量 / 平移留白，最大约 1.35×长边。
    let window_need = (base * 1.35).max(min_size);
    // 原始封面分辨率未知时按常见原图上限 1600 估算，取到真实尺寸后以真实为准。
    let native = crate::artwork::native_side(url)
        .map(|v| v as f32)
        .unwrap_or(1600.0)
        .max(1.0);
    // 原图 × 清晰度百分比给出上限；窗口更小时按窗口实际需要取更小值。
    let cap = (native * clarity).min(window_need);
    // 模糊强度仍然通过降采样实现（越大越糊、越省显存）。
    (cap / blur_div.max(1.0)).clamp(min_size, 4096.0) as u32
}

fn playback_backdrop(
    settings: &crate::settings::Settings,
    image: Option<&str>,
    time: f32,
    width: f32,
    height: f32,
    playing: bool,
) -> AnyElement {
    use crate::settings::PlaybackBackgroundMotion as Motion;
    let source = playback_image_source(&settings.playback_bg_custom_image, image);
    let (deep, rich, glow) = backdrop_palette(settings, source.as_deref());
    let top = lighten(deep, 0.14);
    let bottom = Hsla {
        l: (deep.l * 0.55).max(0.03),
        ..deep
    };
    let mut stack = div()
        .absolute()
        .top(px(0.))
        .left(px(0.))
        .size_full()
        .bg(linear_gradient(
            180.,
            linear_color_stop(top, 0.0),
            linear_color_stop(bottom, 1.0),
        ));
    if let Some(url) = source.filter(|url| !url.is_empty()) {
        use crate::settings::PlaybackBlurMode;
        let blur = settings.playback_bg_blur.clamp(0.0, 100.0);
        let (bw, bh) = if width > 10.0 && height > 10.0 {
            (width, height)
        } else {
            (1280.0, 800.0)
        };
        let base = bw.max(bh);
        let clarity = settings.playback_bg_clarity.clamp(50, 100) as f32 / 100.0;
        let mode = settings.playback_bg_blur_mode;
        // 模糊算法：清晰度决定源图分辨率上限，模糊强度决定降采样倍数。
        // - 高斯：缩小源图 + 双线性放大（平滑模糊），保留最多细节；
        // - 磨砂玻璃：更重的降采样 + 霜面颗粒光斑；
        // - 像素马赛克：强降采样 + 硬边放大。
        // 模糊算法：改为在 artwork 后台线程里对 720px 源封面做真正的柔焦并缓存，
        // 界面只绘制已经模糊好的小图，不再靠把封面缩到十几像素后由 GPU 硬拉大
        // （那样只会得到大像素块，各模式看上去也几乎一样）。
        // - 高斯：纯净柔焦；
        // - 磨砂玻璃：更重的柔焦 + 提亮去饱和 + 霜面颗粒；
        // - 像素马赛克：按模糊值输出低分辨率像素块并量化色阶。
        let art_size = 720u32.min((clarity * 900.0).round().max(360.0) as u32);
        let (out_px, radius, mode_name) = match mode {
            PlaybackBlurMode::Gaussian => (
                (360.0 + clarity * 130.0).round() as u32,
                blur * 0.11,
                "gaussian",
            ),
            PlaybackBlurMode::Glass => (
                (360.0 + clarity * 110.0).round() as u32,
                1.5 + blur * 0.16,
                "glass",
            ),
            PlaybackBlurMode::Pixel => (
                (150.0 - blur * 1.12).clamp(18.0, 150.0).round() as u32,
                0.0,
                "pixel",
            ),
        };
        // 模糊强度为 0 时完全绕过模糊/马赛克管线，直接使用原始高清封面缓存，
        // 不再经过低分辨率放大，避免“设为 0 仍然糊”。
        let backdrop_src = if blur <= 0.01 {
            crate::artwork::artwork_pixels(&url, art_size)
        } else {
            crate::artwork::blurred_backdrop_pixels(&url, out_px, art_size, radius, mode_name)
        };
        let _ = (base, clarity);
        let speed = settings.playback_bg_motion_speed.clamp(0.1, 3.0);
        let t = if playing { time * speed } else { 0.0 };
        let easing = settings.playback_bg_motion_easing;
        let strength = settings.playback_bg_random_strength.clamp(0.0, 2.5);
        // 每首歌一份稳定的种子相位，随机模式才有“这首歌自己的活泼轨迹”。
        let mut h: u32 = 2166136261;
        for b in url.bytes() {
            h ^= b as u32;
            h = h.wrapping_mul(16777619);
        }
        let ph = |k: u32| -> f32 {
            ((h.wrapping_mul(2654435761).wrapping_add(k.wrapping_mul(40503)) % 1000) as f32) / 1000.0
                * std::f32::consts::TAU
        };
        let mut motion = settings.playback_bg_motion;
        if motion == Motion::Random {
            motion = match (h >> 8) % 4 {
                0 => Motion::Zoom,
                1 => Motion::Pan,
                2 => Motion::Rotate,
                _ => Motion::ZoomPan,
            };
        }
        // 方形封面铺在矩形视口之下：side = 视口长边 × (1 + 缩放余量)，
        // 视口（整个界面）在这个方形封面内平移 / 放大缩小。
        let (zoom_extra, nx, ny) = match motion {
            Motion::Off | Motion::Random => (0.0, 0.0, 0.0),
            Motion::Zoom => (
                0.16 * (0.5 + 0.5 * ease_wave(t * 0.62 + ph(1), easing)),
                0.0,
                0.0,
            ),
            Motion::Pan => (
                0.14,
                0.75 * ease_wave(t * 0.50 + ph(2), easing),
                0.60 * ease_wave(t * 0.37 + ph(3), easing),
            ),
            Motion::Rotate => (
                0.16,
                0.72 * ease_wave(t * 0.48 + ph(1), easing),
                0.64 * ease_wave(t * 0.48 + ph(1) + std::f32::consts::FRAC_PI_2, easing),
            ),
            Motion::ZoomPan => (
                0.10 + 0.12 * (0.5 + 0.5 * ease_wave(t * 0.55 + ph(1), easing)),
                0.66 * ease_wave(t * 0.41 + ph(2), easing),
                0.54 * ease_wave(t * 0.33 + ph(3), easing),
            ),
        };
        let zoom_extra = zoom_extra * strength.clamp(0.0, 2.5).min(1.4);
        let side = base * (1.0 + zoom_extra);
        let span_x = ((side - bw) * 0.5).max(0.0);
        let span_y = ((side - bh) * 0.5).max(0.0);
        let nx = (nx * strength).clamp(-0.92, 0.92);
        let ny = (ny * strength).clamp(-0.92, 0.92);
        let left = -(side - bw) * 0.5 + nx * span_x;
        let top_ = -(side - bh) * 0.5 + ny * span_y;
        let mut layer = div()
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .size_full()
            .overflow_hidden()
            .child(
                img(backdrop_src)
                    .absolute()
                    .left(px(left))
                    .top(px(top_))
                    .w(px(side))
                    .h(px(side))
                    .object_fit(ObjectFit::Cover)
                    .opacity(settings.playback_bg_cover_opacity.clamp(0.0, 1.0)),
            );
        if mode == PlaybackBlurMode::Glass {
            // 霜面：柔和冷白光斑 + 斜向玻璃反光，让磨砂和纯高斯有肉眼可见的区别。
            layer = layer
                .child(
                    img(crate::sprites::fog(white(1.0)))
                        .absolute()
                        .left(relative(-0.12))
                        .top(relative(-0.25))
                        .w(relative(0.72))
                        .h(relative(0.95))
                        .opacity(0.12),
                )
                .child(
                    img(crate::sprites::fog(white(1.0)))
                        .absolute()
                        .left(relative(0.55))
                        .top(relative(0.35))
                        .w(relative(0.62))
                        .h(relative(0.88))
                        .opacity(0.09),
                )
                .child(
                    div()
                        .absolute()
                        .top(px(0.))
                        .left(px(0.))
                        .size_full()
                        .bg(linear_gradient(
                            118.,
                            linear_color_stop(Hsla { a: 0.10, ..white(1.0) }, 0.0),
                            linear_color_stop(Hsla { a: 0.0, ..white(1.0) }, 0.42),
                        )),
                );
        }
        // 四角暗角羽化：从四边到四角逐渐加深为主题色，柔化封面铺满后的边线，
        // 同时把动态封面融进整体色调，而不是出现直边/硬边遮挡。
        if settings.playback_bg_vignette && settings.playback_bg_vignette_strength > 0.5 {
            layer = layer.child(
                img(crate::sprites::vignette(
                    Hsla { a: 1.0, ..bottom },
                    settings.playback_bg_vignette_range,
                    settings.playback_bg_vignette_strength,
                ))
                    .absolute()
                    .left(px(0.))
                    .top(px(0.))
                    .w_full()
                    .h_full()
                    .object_fit(ObjectFit::Fill),
            );
        }
        stack = stack.child(layer);
    }
    let overlay_op = settings.playback_bg_overlay_opacity.clamp(0.0, 1.0);
    stack
        .child(
            div()
                .absolute()
                .top(px(0.))
                .left(px(0.))
                .size_full()
                .bg(linear_gradient(
                    180.,
                    linear_color_stop(Hsla { a: 0.30 * overlay_op + 0.08, ..deep }, 0.),
                    linear_color_stop(Hsla { a: 0.82 * overlay_op + 0.10, ..rich }, 1.),
                )),
        )
        .child(
            div()
                .absolute()
                .top(px(0.))
                .left(px(0.))
                .size_full()
                .bg(linear_gradient(
                    130.,
                    linear_color_stop(Hsla { a: 0.14 * overlay_op + 0.04, ..glow }, 0.),
                    linear_color_stop(Hsla { a: 0.0, ..glow }, 0.7),
                )),
        )

        .into_any_element()
}

/// The room the cover and the pane beside it keep together in, at most.
const NP_MAX_WIDTH: f32 = 1280.;
/// How tall the row of tabs is.
const NP_TABS_HEIGHT: f32 = 28.;
/// How far under the strip along the top the cover starts, at the least, and
/// the pane beside it: clear of the tabs over them.
const NP_COVER_TOP: f32 = NP_TABS_HEIGHT + 22.;
/// How much room the cover gives the controls under it: the cover is the
/// window's height less this, and the column the cover and the pane.
const NP_COVER_ROOM: f32 = 436.;
/// The room between the cover's column and the pane beside it.
const NP_GAP: f32 = 72.;

/// Which pane Now Playing shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum NowPane {
    #[default]
    Lyrics,
    Stage,
    Queue,
    Wall,
    /// What an episode is about, in place of its lyrics: `paneShow` in
    /// `ui_nowplaying.go`.
    Show,
    /// What listeners say of the song or episode: `paneComments` in
    /// `ui_nowplaying.go`.
    Comments,
}

pub fn render(view: &mut AppView, window: &mut Window, cx: &mut Context<AppView>) -> AnyElement {
    let theme = cx.theme().clone();
    // Now Playing is its own room, dark whatever the pages are, as MyGo
    // draws it over the window.
    let mut dark = theme.clone();
    let ink = Hsla::from(Rgba {
        r: 0x0b as f32 / 255.0,
        g: 0x0b as f32 / 255.0,
        b: 0x0d as f32 / 255.0,
        a: 1.0,
    });
    dark.background = ink;
    dark.foreground = white(1.0);
    dark.muted = white(0.10);
    dark.muted_foreground = white(0.6);
    dark.border = white(0.08);
    let snapshot = view.player.snapshot();
    let pb_settings = view.settings.clone();
    let player = view.player.clone();
    let lang = view.lang;
    let size = window.viewport_size();
    let width = f32::from(size.width);
    let height = f32::from(size.height);
    // The cover and the pane keep together in the middle of a wide window.
    let pad_x = ((width - NP_MAX_WIDTH) / 2.).max(72.);
    let side = (width * 0.36).min(440.);
    let cover = side.min(height - NP_COVER_ROOM).max(120.);
    // The column is as wide as the cover, but wide enough for the controls.
    let side = cover.max(280.);
    let image = snapshot
        .track
        .as_ref()
        .and_then(|track| track.album.image_url.clone())
        .filter(|url| !url.is_empty());
    // Heavy stage also syncs at render time so toggling the switch in settings
    // reacts immediately; its chosen Folia backdrop fills the stage viewport.
    view.window_scale = window.scale_factor();
    // The heavy stage is a full-window Folia canvas parked directly beneath
    // this transparent window; the untouched Now Playing chrome floats above.
    view.stage_view_rect = Some((0.0, 0.0, width, height));
    let heavy_sync_hue = cx.theme().primary.h * 360.0;
    view.sync_heavy_stage(&snapshot, heavy_sync_hue, cx);
    // 舞台页已还原为 v0.1.0 备份里的原始样式：不再用重型舞台的独立背景覆盖
    // 播放页统一背景，避免舞台和歌词/歌词墙/评论区风格割裂。
    let heavy_bg: Option<AnyElement> = None;
    let heavy_selected = view.settings.floating.heavy_stage
        && crate::style_pack::stage_available();

    // Leaving the wall forgets the song it brought into view, so opening it
    // again finds the one playing.
    if view.now_pane != NowPane::Wall {
        view.wall_at = None;
    }

    // An episode shows what it is about in place of its lyrics or the stage,
    // as `normalizePane` in `ui_nowplaying.go` keeps it.
    let episode = snapshot
        .track
        .as_ref()
        .is_some_and(|track| track.show_id.as_deref().is_some_and(|id| !id.is_empty()));
    if episode {
        if matches!(view.now_pane, NowPane::Lyrics | NowPane::Stage) {
            view.now_pane = NowPane::Show;
        } else if view.now_pane == NowPane::Wall {
            view.now_pane = NowPane::Queue;
        }
    } else if view.now_pane == NowPane::Show {
        view.now_pane = view.lyrics_pane_chosen();
    }
    let can_comments = snapshot
        .track
        .as_ref()
        .is_some_and(|track| view.track_can(track, "comments"));
    if view.now_pane == NowPane::Comments && !can_comments {
        view.now_pane = NowPane::Queue;
    }
    // Keep the comments loaded for what plays, as a tab shows their count.
    if let Some(track) = snapshot.track.as_ref() {
        view.comments_for(track, window, cx);
    }
    let comment_count = view.comment_tab_count();

    let body = match view.now_pane {
        // In heavy mode the light native stage is not rendered at all. While
        // WebView2 starts (or re-enters the Stage tab), show Folia's own dark
        // canvas colour instead of flashing the light stage; once transparent
        // the main window shows the real Folia surface directly below it.
        NowPane::Stage if heavy_selected && view.main_transparent => {
            // The heavy stage keeps the exact same Now Playing layout as the
            // native stage: top bar + tabs above, and the original bottom
            // playback bar (scrubber, cover, transport, clock) as the last
            // flex child. Only the stage viewport itself is left empty so the
            // full-window Folia WebView2 canvas below shows through.
            // Until the host has painted (`main_transparent`), the native
            // light stage stays fully drawn underneath the opaque window, so
            // there is no dark placeholder / loading flash.
            v_flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .relative()
                .child(div().flex_1().min_h_0().w_full())
                .child(stage_bar(view, &snapshot, &player, &dark, cx))
                .into_any_element()
        }
        NowPane::Stage => stage(view, &snapshot, &player, &dark, lang, width, cx),
        NowPane::Wall => wall(
            view, &snapshot, &player, &dark, lang, width, height, window, cx,
        ),
        NowPane::Lyrics | NowPane::Queue | NowPane::Show | NowPane::Comments => body(
            view, &snapshot, &player, &dark, lang, image, cover, side, pad_x, height, window, cx,
        ),
    };

    let stage_ui_op = 1.0;
    let stage_glass = false;
    // With the heavy stage, the entire Now Playing chrome (top bar, window
    // buttons, tabs, transport bar) floats over the full-window Folia canvas
    // and fades out as one when the pointer leaves or goes idle.
    let heavy_chrome = view.main_transparent;
    let ui_reveal = if heavy_chrome { view.np_reveal } else { 1.0 };
    let tabs = h_flex()
        .relative()
        .absolute()
        .top(px(TOP_BAR_HEIGHT))
        .left(px(pad_x))
        .right(px(pad_x))
        .h(px(NP_TABS_HEIGHT))
        .gap(px(6.))
        .items_center()
        .opacity(view.np_reveal * stage_ui_op)
        .when(stage_glass && view.now_pane == NowPane::Stage, |r| {
            r.px(px(10.)).py(px(4.)).rounded(px(14.)).bg(rgba(0xFFFFFF14)).border(px(1.)).border_color(rgba(0xFFFFFF26))
        })
        .child(pane_tabs(episode, can_comments, comment_count, view, cx))
        .when(view.now_pane == NowPane::Stage, |row| {
            if heavy_selected {
                row.child(div().flex_1())
                    .child(heavy_bg_style_button(view, cx))
                    .child(heavy_lyric_style_button(view, cx))
                    .child(heavy_tune_button(view, height, window, cx))
                    .child(heavy_quality_button(view, cx))
                    .child(stage_mode_button(view, cx))
            } else {
                row.child(div().flex_1())
                    .child(stage_style_button(view, cx))
                    .child(stage_mode_button(view, cx))
            }
        });

    // How long another song's backdrop takes to fade in, as `backdropFade`
    // in `backdrop.go` holds it.
    const BACKDROP_FADE: f32 = 0.7;
    let mut old_backdrop: Option<AnyElement> = None;
    let pb_time = if snapshot.playing {
        snapshot.position.as_secs_f32()
    } else {
        0.0
    };
    let background = if let Some(heavy) = heavy_bg {
        view.backdrop_key = None;
        view.backdrop_before = None;
        view.backdrop_fade_at = None;
        heavy
    } else if pb_settings.fog_backdrop && snapshot.track.is_some() {
        view.backdrop_key = None;
        view.backdrop_before = None;
        view.backdrop_fade_at = None;
        let image = snapshot
            .track
            .as_ref()
            .and_then(|track| track.album.image_url.clone());
        let (deep, rich, glow) = backdrop_palette(&pb_settings, image.as_deref());
        if pb_settings.fog_overlay_cover {
            // Overlay mode: the normal cover backdrop stays underneath and the
            // fog drifts over it, so both read together.
            let cover = playback_backdrop(
                &pb_settings,
                image.as_deref(),
                pb_time,
                width,
                height,
                snapshot.playing,
            );
            div()
                .absolute()
                .top(px(0.))
                .left(px(0.))
                .size_full()
                .child(cover)
                .child(
                    div()
                        .absolute()
                        .top(px(0.))
                        .left(px(0.))
                        .size_full()
                        .opacity(0.72)
                        .child(fog_backdrop(deep, rich, glow, pb_time)),
                )
                .into_any_element()
        } else {
            fog_backdrop(deep, rich, glow, pb_time)
        }
    } else if snapshot.track.is_some() {
        let image = snapshot
            .track
            .as_ref()
            .and_then(|track| track.album.image_url.clone());
        let key = format!(
            "{}\0{}",
            image.clone().unwrap_or_default(),
            pb_settings.playback_bg_custom_image
        );
        match &view.backdrop_key {
            Some(prev) if *prev == key => {}
            Some(prev) => {
                view.backdrop_before = Some(prev.clone());
                view.backdrop_fade_at = Some(std::time::Instant::now());
                view.backdrop_key = Some(key);
            }
            None => {
                view.backdrop_key = Some(key);
                view.backdrop_before = None;
                view.backdrop_fade_at = None;
            }
        }
        if let (Some(at), Some(before)) = (view.backdrop_fade_at, view.backdrop_before.clone()) {
            let t = at.elapsed().as_secs_f32() / BACKDROP_FADE;
            if t < 1.0 {
                // Eased out, as the last one fades away.
                let opacity = (1.0 - t).powi(3);
                let before_image = before
                    .split('\0')
                    .next()
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string());
                old_backdrop = Some(
                    div()
                        .absolute()
                        .top(px(0.))
                        .left(px(0.))
                        .size_full()
                        .opacity(opacity)
                        .child(playback_backdrop(
                            &pb_settings,
                            before_image.as_deref(),
                            pb_time,
                            width,
                            height,
                            snapshot.playing,
                        ))
                        .into_any_element(),
                );
            } else {
                view.backdrop_fade_at = None;
                view.backdrop_before = None;
            }
        }
        playback_backdrop(
            &pb_settings,
            image.as_deref(),
            pb_time,
            width,
            height,
            snapshot.playing,
        )
    } else {
        div()
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .size_full()
            .bg(ink)
            .into_any_element()
    };

    // It slides up from below the window as it opens and back down as it
    // closes; growing from the cover, it opens out of the cover in the
    // player bar instead; pulled down, it follows the pointer, as
    // `nowPlayingLayer` in `ui_nowplaying.go` has it.
    let t = view.now_t.clamp(0.0, 1.0);
    let reduce = cx.reduce_motion();
    let grow = view.settings.grow_from_cover;
    let (card_ink, bloom) = np_bloom(t, grow, reduce);
    let (left, top, w, h, radius) = if reduce {
        // With Reduce Motion on it fades in place, as `npStill` in
        // `ui_nowplaying.go` keeps it.
        (0., 0., width, height, 0.)
    } else if grow {
        let from_x = crate::SIDEBAR_WIDTH + 16.;
        let from_y = height - (crate::PLAYER_BAR_HEIGHT + 48.) / 2.;
        let from_size = 48.;
        let k = 1.0 - t;
        let pulled = (view.now_pull / 120.).clamp(0.0, 1.0);
        (
            from_x * k,
            from_y * k + view.now_pull,
            width + (from_size - width) * k,
            height + (from_size - height) * k,
            10. * k + 28. * pulled,
        )
    } else {
        (0., (1.0 - t) * height + view.now_pull, width, height, 0.)
    };
    let (inner_left, inner_top) = if grow && !reduce {
        (-left, -top)
    } else {
        (0., 0.)
    };
    div()
        .id("now-playing")
        .absolute()
        .left(px(left))
        .top(px(top))
        .w(px(w))
        .h(px(h))
        .rounded(px(radius))
        .overflow_hidden()
        .opacity(if reduce { t } else { 1.0 })
        .when(!view.main_transparent, |d| d.bg(ink.opacity(card_ink)))
        .on_hover(cx.listener(|view, hovered: &bool, _, cx| {
            view.set_np_pointer(*hovered, cx);
        }))
        // While the heavy stage chrome is faded out, a click only wakes the
        // UI instead of landing on an invisible tab or transport button.
        .capture_any_mouse_down(cx.listener(|view, _: &MouseDownEvent, _, cx| {
            if view.folia_stage_active() && view.np_reveal < 0.01 {
                view.np_move_at = Instant::now();
                view.np_reveal = 1.0;
                view.np_reveal_gen += 1;
                cx.notify();
                cx.stop_propagation();
            }
        }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|view, event: &MouseDownEvent, _, _| {
                if !view.now_playing {
                    return;
                }
                // The WebView2 host stays parked behind this opaque window
                // while the page is pulled, so the card follows the pointer
                // with the same dark surface and spring as the other panes.
                let y = f32::from(event.position.y);
                // Only the top strip pulls the page down, so clicks on the
                // comments, lyrics and cover never leave a stale drag behind.
                if y > TOP_BAR_HEIGHT + 12. {
                    return;
                }
                view.now_pull_start = Some(y);
                view.now_held = false;
                view.now_pull_v = 0.0;
                view.now_pull_last = Some((std::time::Instant::now(), y));
            }),
        )
        .on_mouse_move(cx.listener(|view, event: &MouseMoveEvent, window, cx| {
            if view.now_pull_start.is_none() && !view.now_held {
                return;
            }
            if !event.dragging() {
                // The button was let go where the mouse-up never reached us.
                release_now_pull(view, window, cx);
                return;
            }
            if view.scrub.is_some() {
                return;
            }
            let Some(start) = view.now_pull_start else {
                return;
            };
            let y = f32::from(event.position.y);
            let dy = y - start;
            if !view.now_held && dy.abs() < 3.0 {
                return;
            }
            view.now_held = true;
            let height = f32::from(window.viewport_size().height);
            // Pulled up, it gives less and less; dragged down, it stops at
            // the window's bottom edge.
            let pull = if dy >= 0.0 { dy } else { dy * 0.35 };
            view.now_pull = pull.clamp(-height * 0.4, height);
            let now = std::time::Instant::now();
            if let Some((at, last_y)) = view.now_pull_last {
                let dt = now.duration_since(at).as_secs_f32();
                if dt > 0.001 {
                    view.now_pull_v = (y - last_y) / dt;
                }
            }
            view.now_pull_last = Some((now, y));
            // Dragging it most of the way down closes it right there, so it
            // can never stick at the bottom waiting for a release outside.
            if view.now_pull >= height * 0.38 {
                view.now_pull_start = None;
                view.now_held = false;
                view.now_pull_v = 0.0;
                view.now_playing = false;
                view.start_now_animation(cx);
            }
            cx.notify();
        }))
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(|view, _: &MouseUpEvent, window, cx| {
                release_now_pull(view, window, cx);
            }),
        )
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|view, _: &MouseUpEvent, window, cx| {
                release_now_pull(view, window, cx);
            }),
        )
        .child(
            div()
                .absolute()
                .left(px(inner_left))
                .top(px(inner_top))
                .w(px(width))
                .h(px(height))
                .opacity(bloom)
                .when(!view.main_transparent, |d| d.child(background).children(old_backdrop)),
        )
        .child(
            div()
                .absolute()
                .left(px(inner_left))
                .top(px(inner_top))
                .w(px(width))
                .h(px(height))
                .child(
            v_flex()
                .size_full()
                .opacity(ui_reveal)
                .child(
                    // The top strip drags the window; the chevron closes the
                    // view, centered over it as MyGo draws it. The window
                    // buttons take the strip's right end rather than float
                    // over it, so a click there is theirs, not the dragging.
                    h_flex()
                        .h(px(TOP_BAR_HEIGHT))
                        .flex_shrink_0()
                        .items_center()
                        .child(
                            // As wide as the buttons on the right, so the
                            // chevron stays over the middle of the window.
                            div()
                                .w(px(46. * 3.))
                                .h_full()
                                .window_control_area(WindowControlArea::Drag),
                        )
                        .child(
                            div()
                                .flex_1()
                                .h_full()
                                .window_control_area(WindowControlArea::Drag),
                        )
                        .child(
                            div()
                                .id("np-close")
                                .flex()
                                .items_center()
                                .justify_center()
                                .size(px(32.))
                                .rounded_full()
                                .cursor_pointer()
                                .opacity(if heavy_chrome { 1.0 } else { view.np_reveal * stage_ui_op })
                                .when(stage_glass && view.now_pane == NowPane::Stage, |d| d.bg(rgba(0xFFFFFF12)))
                                .hover(move |this| this.bg(white(0.12)))
                                .child(
                                    Icon::new(IconName::ChevronDown)
                                        .size(px(22.))
                                        .text_color(white(0.7)),
                                )
                                .on_click(cx.listener(|view, _, _, cx| {
                                    view.now_playing = false;
                                    cx.notify();
                                })),
                        )
                        .child(
                            div()
                                .flex_1()
                                .h_full()
                                .window_control_area(WindowControlArea::Drag),
                        )
                        .children(crate::app_view::window_controls(window, &dark, cx)),
                )
                .child(body),
                )
                .child(tabs),
            )

        .on_mouse_move(cx.listener(|view, _: &MouseMoveEvent, _window, cx| {
            view.np_move_at = Instant::now();
            if view.np_reveal < 0.999 {
                view.np_reveal = 1.0;
                view.np_reveal_gen += 1;
                cx.notify();
            }
        }))        .into_any_element()
}

/// A smooth 0-to-1 ramp between `a` and `b`.
pub(crate) fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    if b <= a {
        return if x >= b { 1.0 } else { 0.0 };
    }
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The card's own ink and its backdrop as Now Playing opens: growing out of
/// the bar's cover, near the bar it is only the cover, the rest gone clear,
/// as `nowPlayingLayer` in `ui_nowplaying.go` has it.
pub(crate) fn np_bloom(t: f32, grow: bool, reduce: bool) -> (f32, f32) {
    if t < 1.0 && grow && !reduce {
        (smoothstep(0.0, 0.35, t), smoothstep(0.05, 0.55, t))
    } else {
        (1.0, 1.0)
    }
}

/// The page proper: the cover and what plays under it on the left, the words
/// or the queue beside it.
#[allow(clippy::too_many_arguments)]
fn body(
    view: &mut AppView,
    snapshot: &Snapshot,
    player: &Player,
    theme: &Theme,
    lang: Language,
    image: Option<String>,
    cover_size: f32,
    side: f32,
    pad_x: f32,
    height: f32,
    window: &mut Window,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let track = snapshot.track.as_ref();
    let title = track
        .map(|track| track.name.clone())
        .unwrap_or_else(|| i18n::tr(lang, "Not Playing").into());
    let credits: AnyElement = match track {
        Some(track) => home::artist_links(
            "np-credits",
            track,
            15.,
            white(0.6),
            white(1.0),
            true,
            view,
            cx,
        ),
        None => div().into_any_element(),
    };
    let position =
        player_bar::shown_position(snapshot.position, snapshot.duration, view.scrub);
    let remaining = snapshot.duration.saturating_sub(position);
    let accent = lighten(theme.primary, 0.35);
    let player_style = view.settings.player_style;
    let cover_offset = view
        .cover_drag
        .map(|drag| drag.offset)
        .or_else(|| view.cover_spring.map(|(offset, _)| offset))
        .unwrap_or_else(|| {
            swipe_offset(view.cover_swipe, cover_size) + view.cover_enter * cover_size
        });
    let status = if snapshot.loading {
        i18n::tr(lang, "Buffering…").to_string()
    } else {
        format!("-{}", crate::clock(remaining.as_millis() as i64))
    };

    let t = if cx.reduce_motion() { 1.0 } else { view.now_t };
    let (title_opacity, title_lift) = rise_at(t, 1.0);
    let (bar_opacity, bar_lift) = rise_at(t, 2.0);
    let (controls_opacity, controls_lift) = rise_at(t, 3.0);
    let (volume_opacity, volume_lift) = rise_at(t, 4.0);
    let column = v_flex()
        .w(px(side))
        .h_full()
        .flex_shrink_0()
        .justify_center()
        .child(drag_cover(
            cover_box(image, cover_size, theme, player_style, snapshot),
            cover_size,
            cover_offset,
            view.cover_shine,
            view.cover_pointer,
            player_style,
            i18n::tr(lang, "Album Cover"),
            cx,
        ))
        .child(
            h_flex()
                .relative()
                .top(px(title_lift))
                .opacity(title_opacity)
                .w_full()
                .mt(px(36.))
                .mb(px(18.))
                .gap(px(8.))
                .items_center()
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(4.))
                        .children(
                            (!snapshot.radio.is_empty())
                                .then(|| radio_chip(snapshot, lang, cx)),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(px(22.))
                                .font_bold()
                                .text_color(white(1.0))
                                .child(title),
                        )
                        .child(credits),
                )
                .children(track.and_then(|track| {
                    home::like_button(
                        "like-now-playing",
                        track,
                        22.,
                        white(0.7),
                        view,
                        theme,
                        cx,
                    )
                }))
                .children(track.map(|track| {
                    crate::song_menu::more_button(
                        "np-menu",
                        track,
                        22.,
                        white(0.7),
                        white(0.12),
                        view,
                        cx,
                    )
                })),
        )
        .child(
            div()
                .relative()
                .top(px(bar_lift))
                .opacity(bar_opacity)
                .child(scrubber(view, snapshot, 16., accent, view.settings.smoke, cx)),
        )
        .child(
            h_flex()
                .relative()
                .top(px(bar_lift))
                .opacity(bar_opacity)
                .w_full()
                .h(px(16.))
                .items_center()
                .child(
                    div()
                        .text_size(px(11.))
                        .font_features(crate::tabular())
                        .text_color(white(0.5))
                        .child(crate::clock(position.as_millis() as i64)),
                )
                .child(div().flex_1())
                .children(
                    is_lossless(snapshot.stream.as_ref()).then(|| quality_badge(lang)),
                )
                .child(div().flex_1())
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(white(0.5))
                        .child(status),
                ),
        )
        .child(
            div()
                .relative()
                .top(px(controls_lift))
                .opacity(controls_opacity)
                .w_full()
                .mt(px(14.))
                .mb(px(18.))
                .child(controls(snapshot, player, accent, 28.)),
        )
        .child(
            div()
                .relative()
                .top(px(volume_lift))
                .opacity(volume_opacity)
                .child(volume_row(snapshot, view, cx)),
        );

    let pane = v_flex()
        .relative()
        .top(px(bar_lift))
        .opacity(bar_opacity)
        .flex_1()
        .min_w_0()
        .min_h_0()
        // The pane starts where the cover does as tall as its room, below the
        // tabs, which come and go over it.
        .child(div().h(px(NP_COVER_TOP)).flex_shrink_0())
        .child(match view.now_pane {
            NowPane::Lyrics => lyrics_pane(view, snapshot, lang, height, window, cx),
            NowPane::Show => show_pane(snapshot, lang, view),
            NowPane::Comments => comments_pane(view, theme, lang, window, cx),
            _ => queue(snapshot, player, lang, view, window, cx),
        });

    h_flex()
        .flex_1()
        .min_h_0()
        .w_full()
        .px(px(pad_x))
        .pb(px(44.))
        .gap(px(NP_GAP))
        .items_stretch()
        .child(column)
        .child(pane)

        .into_any_element()
}

/// What letting go of the cover does: go to the next song or the one before,
/// or spring back where it was, as `letSwipeGo` and the cover's drag in
/// `ui_cover.go` decide it.
pub(crate) enum CoverRelease {
    Next,
    Prev,
    Settle,
}

/// What a cover dragged `offset` and let go at `velocity` (pixels a second)
/// does for a cover `size` across, as `ui_cover.go` reads a drag or a flick.
pub(crate) fn cover_release(offset: f32, velocity: f32, size: f32) -> CoverRelease {
    let size = size.max(1.0);
    let flick = velocity.abs() >= size * 2.4;
    if offset <= -size * 0.4 || (flick && velocity < 0.0 && offset <= -size * 0.12) {
        CoverRelease::Next
    } else if offset >= size * 0.4 || (flick && velocity > 0.0 && offset >= size * 0.12) {
        CoverRelease::Prev
    } else {
        CoverRelease::Settle
    }
}

/// How far a swipe of `swipe` pixels moves the cover of `size` across, held
/// back past half its width as `rubber` in `ui_cover.go` holds it.
pub(crate) fn swipe_offset(swipe: f32, size: f32) -> f32 {
    let size = size.max(1.0);
    let edge = size * 0.5;
    if swipe.abs() <= edge {
        swipe
    } else {
        swipe.signum() * (edge + (swipe.abs() - edge) * 0.3)
    }
}

/// What letting a swipe go does, as `letSwipeGo` in `ui_cover.go` decides:
/// a swipe past three tenths of the cover's width changes the song.
pub(crate) fn swipe_release(swipe: f32, size: f32) -> CoverRelease {
    let size = size.max(1.0);
    if swipe <= -size * 0.3 {
        CoverRelease::Next
    } else if swipe >= size * 0.3 {
        CoverRelease::Prev
    } else {
        CoverRelease::Settle
    }
}

/// How far the nth part of Now Playing has faded and lifted into place as
/// it opens, as `npRise` in `ui_nowplaying.go` staggers them: each starts a
/// little after the one before and comes up over four tenths of the way.
pub(crate) fn rise_at(t: f32, n: f32) -> (f32, f32) {
    let t = t.clamp(0.0, 1.0);
    if t >= 1.0 {
        return (1.0, 0.0);
    }
    let from = 0.3 + 0.07 * n;
    let x = ((t - from) / 0.4).clamp(0.0, 1.0);
    let k = x * x * (3.0 - 2.0 * x);
    (k, 24.0 * (1.0 - k))
}

/// One 16 ms step of the fade `reveal` in `ui_nowplaying.go` takes over
/// 200 ms as the pointer enters or leaves Now Playing.
pub(crate) fn reveal_step(value: f32, target: f32, dt: f32) -> f32 {
    let step = dt.clamp(0.0, 0.032) / 0.2;
    if value < target {
        (value + step).min(target)
    } else {
        (value - step).max(target)
    }
}

/// One step of a cover sliding in to rest from a fraction of its width
/// away, under `coverSlide`'s spring, resting exactly once it is all but
/// there.
pub(crate) fn slide_step(value: f32, velocity: f32, dt: f32) -> (f32, f32) {
    let dt = dt.clamp(0.0, 0.032);
    let accel = -220.0 * value - 20.0 * velocity;
    let velocity = velocity + accel * dt;
    let value = value + velocity * dt;
    if value.abs() < 0.002 && velocity.abs() < 0.02 {
        (0.0, 0.0)
    } else {
        (value, velocity)
    }
}

/// One step of a cover springing back to rest, under `coverSwing`'s pull
/// and damping, resting exactly once it is all but there.
pub(crate) fn settle_step(offset: f32, velocity: f32, dt: f32) -> (f32, f32) {
    let dt = dt.clamp(0.0, 0.032);
    let accel = -180.0 * offset - 18.0 * velocity;
    let velocity = velocity + accel * dt;
    let offset = offset + velocity * dt;
    if offset.abs() < 0.5 && velocity.abs() < 8.0 {
        (0.0, 0.0)
    } else {
        (offset, velocity)
    }
}

/// The cover under the pointer: dragged across, it swings as it goes, and
/// flung past two fifths of its width it changes the song, to the left for
/// the next and to the right for the one before, as `npCover` in
/// `ui_cover.go` does.
fn drag_cover(
    inner: AnyElement,
    size: f32,
    offset: f32,
    shine: f32,
    pointer: (f32, f32),
    style: PlayerStyle,
    label: &'static str,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let glare = (shine > 0.01 && style == PlayerStyle::Cover).then(|| {
        // A soft pool of light under the pointer rather than a stack of
        // circles: a radial gradient whose core and gaussian falloff match
        // `glareShader` in `ui_cover.go`.
        let outer = size * (0.16 + 0.225 * 2.4);
        let left = size * pointer.0 - outer;
        let top = size * pointer.1 - outer;
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .rounded(px(16.))
            .overflow_hidden()
            .child(
                img(crate::sprites::glare())
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    .size(px(outer * 2.0))
                    .opacity((0.30 * shine).clamp(0.0, 1.0)),
            )
    });
    let entity = cx.entity();
    div()
        .id("np-cover")
        .relative()
        .size(px(size))
        .flex_shrink_0()
        .cursor_pointer()
        .aria_label(label)
        .on_hover(cx.listener(|view, hovered: &bool, _, cx| {
            view.set_cover_hover(*hovered, cx);
        }))
        .on_prepaint(move |bounds, _, cx| {
            entity.update(cx, |view, _| view.cover_origin = Some(bounds.origin));
        })
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |view, event: &MouseDownEvent, _, cx| {
                view.cover_spring_gen += 1;
                view.cover_spring = None;
                view.cover_swipe_gen += 1;
                view.cover_swipe = 0.0;
                view.cover_drag = Some(crate::app_view::CoverDrag {
                    start: f32::from(event.position.x),
                    offset: 0.0,
                    velocity: 0.0,
                    last_offset: 0.0,
                    last: std::time::Instant::now(),
                });
                cx.notify();
            }),
        )
        .on_mouse_move(cx.listener(move |view, event: &MouseMoveEvent, _, cx| {
            if !event.dragging() {
                // The glare follows the pointer across the cover, as `gx`
                // and `gy` in `ui_cover.go` do.
                if let Some(origin) = view.cover_origin {
                    let x = (f32::from(event.position.x - origin.x) / size).clamp(0.0, 1.0);
                    let y = (f32::from(event.position.y - origin.y) / size).clamp(0.0, 1.0);
                    if (view.cover_pointer.0 - x).abs() > 0.002
                        || (view.cover_pointer.1 - y).abs() > 0.002
                    {
                        view.cover_pointer = (x, y);
                        cx.notify();
                    }
                }
                return;
            }
            let Some(drag) = view.cover_drag.as_mut() else {
                return;
            };
            let delta = f32::from(event.position.x) - drag.start;
            let limit = size * 1.5;
            let offset = delta.clamp(-limit, limit);
            let now = std::time::Instant::now();
            let dt = now.duration_since(drag.last).as_secs_f32();
            if dt > 0.0005 {
                drag.velocity = (offset - drag.last_offset) / dt;
                drag.last = now;
                drag.last_offset = offset;
            }
            drag.offset = offset;
            if delta <= -size * 0.4 {
                view.cover_drag = None;
                view.player.next();
            } else if delta >= size * 0.4 {
                view.cover_drag = None;
                view.player.prev();
            }
            cx.notify();
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(move |view, _: &MouseUpEvent, _, cx| {
                let Some(drag) = view.cover_drag.take() else {
                    return;
                };
                match cover_release(drag.offset, drag.velocity, size) {
                    CoverRelease::Next => {
                        view.player.next();
                        view.cover_spring = None;
                        cx.notify();
                    }
                    CoverRelease::Prev => {
                        view.player.prev();
                        view.cover_spring = None;
                        cx.notify();
                    }
                    CoverRelease::Settle => {
                        view.settle_cover(drag.offset, drag.velocity, cx.reduce_motion(), cx);
                    }
                }
            }),
        )
        .on_scroll(cx.listener(move |view, event: &ScrollEvent, _, cx| {
            if view.cover_drag.is_some() {
                return;
            }
            let ScrollDelta::Pixels(delta) = event.delta else {
                return;
            };
            let dx = f32::from(delta.x);
            let dy = f32::from(delta.y);
            if dx == 0.0 || (view.cover_swipe == 0.0 && dx.abs() <= dy.abs()) {
                return;
            }
            let next = view.cover_swipe - dx;
            view.swipe_cover(next, size, cx);
        }))
        .child(
            div()
                .relative()
                .left(px(offset))
                .opacity(1.0 - 0.6 * (offset.abs() / size).min(1.0))
                .child(inner)
                .children(glare),
        )

        .into_any_element()
}

/// The cover, or the same room dark while it loads; or the retro player the
/// settings ask for, as `retroPlayer` in `ui_retro.go` draws it.
fn cover_box(
    image: Option<String>,
    size: f32,
    _theme: &Theme,
    style: PlayerStyle,
    snapshot: &Snapshot,
) -> AnyElement {
    match style {
        PlayerStyle::Cover => match image {
            Some(url) => crate::lazy::art(
                "np-cover",
                &url,
                600,
                crate::lazy::ArtSize::Square(size),
                |src| img(src).size_full().rounded(px(16.)).into_any_element(),
            ),
            // While the cover loads, or when there is none: a dark diagonal
            // gradient with a note, as the `missingFn` box in `ui_cover.go`
            // draws it.
            None => div()
                .size(px(size))
                .flex_shrink_0()
                .rounded(px(16.))
                .border(px(1.))
                .border_color(white(0.07))
                .bg(linear_gradient(
                    160.,
                    linear_color_stop(Hsla::from(rgb(0x54545c)), 0.),
                    linear_color_stop(Hsla::from(rgb(0x26262c)), 1.),
                ))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    Icon::new(IconName::Music)
                        .size(px(size * 0.3))
                        .text_color(white(0.32)),
                )
                .into_any_element(),
        },
        PlayerStyle::Vinyl => vinyl_cover(image, size, snapshot),
        PlayerStyle::Cassette => {
            let title = snapshot
                .track
                .as_ref()
                .map(|track| track.name.clone())
                .unwrap_or_default();
            cassette_cover(image, &title, size, snapshot.position)
        }
    }
}

/// A record turning on a turntable, its label the cover: the tonearm lies on
/// it while music plays, at the edge as a song starts and nearing the label
/// as it ends, and rests beside it while paused, as `turntable` in
/// `ui_retro.go` draws it.
fn vinyl_cover(image: Option<String>, size: f32, snapshot: &Snapshot) -> AnyElement {
    let disc = size * 0.84;
    let label = disc * 0.42;
    let spin = (snapshot.position.as_secs_f32() * 200.0) % 360.0;
    let duration = snapshot.duration.as_secs_f32();
    let progress = if duration > 0.0 {
        (snapshot.position.as_secs_f32() / duration).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let art = match image {
        Some(url) => crate::lazy::art(
            "np-vinyl-label",
            &url,
            600,
            crate::lazy::ArtSize::Square(label),
            |src| img(src).size_full().rounded_full().into_any_element(),
        ),
        None => div()
            .size(px(label))
            .rounded_full()
            .bg(white(0.18))
            .flex()
            .items_center()
            .justify_center()
            .child(
                Icon::new(IconName::Music)
                    .size(px(label * 0.4))
                    .text_color(white(0.45)),
            )
            .into_any_element(),
    };
    let grooves = canvas(
        |_, _, _| {},
        move |area, _, window, _| {
            let width = f32::from(area.size.width);
            let height = f32::from(area.size.height);
            let cx = f32::from(area.origin.x) + width / 2.;
            let cy = f32::from(area.origin.y) + height / 2.;
            let r = width.min(height) / 2.;
            for f in [0.52, 0.60, 0.68, 0.76, 0.84, 0.92] {
                stroke_circle(window, cx, cy, r * f, 1.0, white(0.055));
            }
            // The light falling across the record, turning with it.
            let start = spin.to_radians();
            for offset in [start, start + std::f32::consts::PI] {
                let mut points = vec![point(px(cx), px(cy))];
                for step in 0..=8 {
                    let angle = offset + 0.5 * step as f32 / 8.0;
                    points.push(point(
                        px(cx + r * angle.cos()),
                        px(cy + r * angle.sin()),
                    ));
                }
                let mut path = PathBuilder::fill();
                path.add_polygon(&points, true);
                if let Ok(path) = path.build() {
                    window.paint_path(path, white(0.045));
                }
            }
            // A mark on the label, turning with it.
            let angle = (spin + 37.0).to_radians();
            let reach = r * 0.42 * 0.86;
            stroke_line(
                window,
                cx + reach * 0.25 * angle.cos(),
                cy + reach * 0.25 * angle.sin(),
                cx + reach * angle.cos(),
                cy + reach * angle.sin(),
                1.5,
                white(0.22),
            );
        },
    );
    div()
        .relative()
        .size(px(size))
        .flex_shrink_0()
        .rounded(px(16.))
        .overflow_hidden()
        .bg(linear_gradient(
            140.,
            linear_color_stop(crate::sidebar::ink(0x28, 0x28, 0x2e, 1.0), 0.),
            linear_color_stop(crate::sidebar::ink(0x0e, 0x0e, 0x11, 1.0), 1.),
        ))
        .border_1()
        .border_color(white(0.08))
        .shadow(vec![BoxShadow::new(px(0.), px(24.), crate::sidebar::ink(0, 0, 0, 0.55))
            .blur_radius(px(48.))
            .spread_radius(px(-10.))])
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .relative()
                .size(px(disc))
                .rounded_full()
                .bg(crate::sidebar::ink(0x09, 0x09, 0x0b, 1.0))
                .border_1()
                .border_color(white(0.10))
                .shadow(vec![BoxShadow::new(px(0.), px(8.), crate::sidebar::ink(0, 0, 0, 0.5))
                    .blur_radius(px(24.))])
                .flex()
                .items_center()
                .justify_center()
                .child(art)
                .child(grooves.absolute().top(px(0.)).left(px(0.)).size_full()),
        )
        .child(tonearm_canvas(snapshot.playing, progress))

        .into_any_element()
}

/// The turntable's tonearm, from its pivot: at rest beside the record while
/// paused, on it while playing, nearing the label as the song ends.
fn tonearm_canvas(playing: bool, progress: f32) -> AnyElement {
    canvas(
        |_, _, _| {},
        move |area, _, window, _| {
            let s = f32::from(area.size.width);
            let ox = f32::from(area.origin.x);
            let oy = f32::from(area.origin.y);
            let pivot = (ox + s * 0.9, oy + s * 0.06);
            let length = s * 0.7;
            let angle = if playing {
                (18.0 + 16.0 * progress).to_radians()
            } else {
                (-15.0f32).to_radians()
            };
            let end = (
                pivot.0 - angle.sin() * length,
                pivot.1 + angle.cos() * length,
            );
            stroke_line(
                window,
                pivot.0,
                pivot.1,
                end.0,
                end.1,
                s * 0.016,
                white(0.55),
            );
            fill_circle(window, end.0, end.1, s * 0.045, white(0.72));
            fill_circle(window, pivot.0, pivot.1, s * 0.055, crate::sidebar::ink(0x2a, 0x2a, 0x30, 1.0));
            stroke_circle(window, pivot.0, pivot.1, s * 0.055, 1.5, white(0.28));
        },
    )
    .absolute()
    .top(px(0.))
    .left(px(0.))
    .size_full()
    .into_any_element()
}

/// A cassette's reels turning, the tape going from one to the other, as
/// `cassette` in `ui_retro.go` draws it.
fn cassette_cover(image: Option<String>, title: &str, size: f32, position: Duration) -> AnyElement {
    let body_w = size * 0.86;
    let body_h = size * 0.56;
    let label_w = body_w * 0.78;
    let label_h = body_h * 0.40;
    let window_w = body_w * 0.56;
    let window_h = body_h * 0.40;
    let spin = (position.as_secs_f32() * 150.0) % 360.0;
    let thumb = label_h * 0.68;
    let art = match image {
        Some(url) => crate::lazy::art(
            "np-cassette-thumb",
            &url,
            600,
            crate::lazy::ArtSize::Square(thumb),
            |src| img(src).size_full().rounded(px(3.)).into_any_element(),
        ),
        None => div()
            .size(px(thumb))
            .rounded(px(3.))
            .bg(white(0.10))
            .flex()
            .items_center()
            .justify_center()
            .child(
                Icon::new(IconName::Music)
                    .size(px(thumb * 0.5))
                    .text_color(white(0.4)),
            )
            .into_any_element(),
    };
    let reels = canvas(
        |_, _, _| {},
        move |area, _, window, _| {
            let width = f32::from(area.size.width);
            let height = f32::from(area.size.height);
            let ox = f32::from(area.origin.x);
            let oy = f32::from(area.origin.y);
            for (index, fraction) in [0.28f32, 0.72].into_iter().enumerate() {
                let cx = ox + width * fraction;
                let cy = oy + height * 0.5;
                let r = height * 0.36;
                fill_circle(window, cx, cy, r, white(0.07));
                stroke_circle(window, cx, cy, r * 0.52, 1.5, white(0.32));
                let base = (spin + index as f32 * 60.0).to_radians();
                for spoke in 0..3 {
                    let angle = base + spoke as f32 * std::f32::consts::TAU / 3.0;
                    stroke_line(
                        window,
                        cx + r * 0.2 * angle.cos(),
                        cy + r * 0.2 * angle.sin(),
                        cx + r * 0.52 * angle.cos(),
                        cy + r * 0.52 * angle.sin(),
                        1.5,
                        white(0.42),
                    );
                }
                fill_circle(window, cx, cy, r * 0.12, white(0.5));
            }
        },
    );
    div()
        .relative()
        .size(px(size))
        .flex_shrink_0()
        .rounded(px(16.))
        .overflow_hidden()
        .bg(linear_gradient(
            160.,
            linear_color_stop(crate::sidebar::ink(0x2a, 0x2a, 0x30, 1.0), 0.),
            linear_color_stop(crate::sidebar::ink(0x12, 0x12, 0x16, 1.0), 1.),
        ))
        .border_1()
        .border_color(white(0.08))
        .shadow(vec![BoxShadow::new(px(0.), px(24.), crate::sidebar::ink(0, 0, 0, 0.55))
            .blur_radius(px(48.))
            .spread_radius(px(-10.))])
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .relative()
                .w(px(body_w))
                .h(px(body_h))
                .rounded(px(10.))
                .bg(linear_gradient(
                    150.,
                    linear_color_stop(crate::sidebar::ink(0x44, 0x40, 0x3e, 1.0), 0.),
                    linear_color_stop(crate::sidebar::ink(0x24, 0x22, 0x23, 1.0), 1.),
                ))
                .border_1()
                .border_color(white(0.14))
                .shadow(vec![BoxShadow::new(px(0.), px(10.), crate::sidebar::ink(0, 0, 0, 0.45))
                    .blur_radius(px(22.))
                    .spread_radius(px(-6.))])
                .child(
                    h_flex()
                        .absolute()
                        .left(px((body_w - label_w) / 2.))
                        .top(px(body_h * 0.08))
                        .w(px(label_w))
                        .h(px(label_h))
                        .px(px(8.))
                        .gap(px(8.))
                        .items_center()
                        .rounded(px(4.))
                        .bg(white(0.07))
                        .border_1()
                        .border_color(white(0.10))
                        .child(art)
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px((body_h * 0.11).clamp(9., 14.)))
                                        .font_bold()
                                        .text_color(white(0.78))
                                        .child(title.to_string()),
                                )
                                .child(
                                    div()
                                        .text_size(px(9.))
                                        .text_color(white(0.35))
                                        .child("A · SP"),
                                ),
                        ),
                )
                .child(
                    div()
                        .absolute()
                        .left(px((body_w - window_w) / 2.))
                        .top(px(body_h * 0.56))
                        .w(px(window_w))
                        .h(px(window_h))
                        .rounded(px(8.))
                        .overflow_hidden()
                        .bg(crate::sidebar::ink(0x08, 0x08, 0x0a, 1.0))
                        .border_1()
                        .border_color(white(0.08))
                        .child(reels.absolute().top(px(0.)).left(px(0.)).size_full()),
                ),
        )

        .into_any_element()
}

/// Points around a circle, for paths the canvas paints.
fn circle_points(cx: f32, cy: f32, r: f32, segments: usize) -> Vec<Point<Pixels>> {
    (0..segments)
        .map(|index| {
            let angle = std::f32::consts::TAU * index as f32 / segments as f32;
            point(px(cx + r * angle.cos()), px(cy + r * angle.sin()))
        })
        .collect()
}

/// A stroked circle on a canvas.
pub(crate) fn stroke_circle(window: &mut Window, cx: f32, cy: f32, r: f32, width: f32, color: Hsla) {
    let mut path = PathBuilder::stroke(px(width));
    path.add_polygon(&circle_points(cx, cy, r, 48), true);
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

/// A filled circle on a canvas.
pub(crate) fn fill_circle(window: &mut Window, cx: f32, cy: f32, r: f32, color: Hsla) {
    let mut path = PathBuilder::fill();
    path.add_polygon(&circle_points(cx, cy, r, 48), true);
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

/// A stroked line on a canvas.
fn stroke_line(
    window: &mut Window,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    width: f32,
    color: Hsla,
) {
    let mut path = PathBuilder::stroke(px(width));
    path.move_to(point(px(x1), px(y1)));
    path.line_to(point(px(x2), px(y2)));
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

/// The seek bar alone, as MyGo draws it on Now Playing: no clock beside it,
/// the times under it.
fn scrubber(
    view: &AppView,
    snapshot: &Snapshot,
    height: f32,
    accent: Hsla,
    smoke: bool,
    cx: &mut Context<AppView>,
) -> AnyElement {
    // The played part brightens towards the playhead's color.
    let fill = Hsla {
        a: 0.9,
        ..accent
    };
    player_bar::scrubber_on_dark(
        view,
        snapshot,
        height,
        white(0.18),
        fill,
        player_bar::smoking(smoke, snapshot),
        cx,
    )
    .into_any_element()
}

/// The transport: what plays before and after, and how it repeats.
fn controls(snapshot: &Snapshot, player: &Player, accent: Hsla, size: f32) -> AnyElement {
    let repeat_icon = match snapshot.repeat {
        Repeat::Off => IconName::RepeatOff,
        Repeat::All => IconName::Repeat,
        Repeat::One => IconName::Repeat1,
    };
    let shuffle_player = player.clone();
    let repeat_player = player.clone();
    let play_player = player.clone();
    let prev_player = player.clone();
    let next_player = player.clone();
    let gap = size * 0.5;
    let small = size * 0.62;
    let big = size * 0.85;
    let play_icon = size * 1.25;
    let hover = Hsla::from(Rgba {
        r: 0.5,
        g: 0.5,
        b: 0.5,
        a: 0.14,
    });
    h_flex()
        .w_full()
        .justify_center()
        .gap(px(gap))
        .items_center()
        .child(
            div()
                .id("np-shuffle")
                .flex()
                .items_center()
                .justify_center()
                .size(px(small + 16.))
                .rounded_full()
                .cursor_pointer()
                .hover(move |this| this.bg(hover))
                .child(
                    Icon::new(IconName::Shuffle)
                        .size(px(small))
                        .text_color(if snapshot.shuffle { accent } else { white(0.45) }),
                )
                .on_click(move |_, _, _| shuffle_player.toggle_shuffle()),
        )
        .child(
            div()
                .id("np-prev")
                .flex()
                .items_center()
                .justify_center()
                .size(px(big + 16.))
                .rounded_full()
                .cursor_pointer()
                .hover(move |this| this.bg(hover))
                .child(
                    Icon::new(IconName::SkipBack)
                        .size(px(big))
                        .text_color(white(1.0)),
                )
                .on_click(move |_, _, _| prev_player.prev()),
        )
        .child(
            div()
                .id("np-toggle")
                .flex()
                .items_center()
                .justify_center()
                .size(px(play_icon + 16.))
                .rounded_full()
                .cursor_pointer()
                .hover(move |this| this.bg(hover))
                .child(
                    Icon::new(if snapshot.playing {
                        IconName::Pause
                    } else {
                        IconName::Play
                    })
                    .size(px(play_icon))
                    .text_color(white(1.0)),
                )
                .on_click(move |_, _, _| play_player.toggle_play()),
        )
        .child(
            div()
                .id("np-next")
                .flex()
                .items_center()
                .justify_center()
                .size(px(big + 16.))
                .rounded_full()
                .cursor_pointer()
                .hover(move |this| this.bg(hover))
                .child(
                    Icon::new(IconName::SkipForward)
                        .size(px(big))
                        .text_color(white(1.0)),
                )
                .on_click(move |_, _, _| next_player.next()),
        )
        .child(
            div()
                .id("np-repeat")
                .flex()
                .items_center()
                .justify_center()
                .size(px(small + 16.))
                .rounded_full()
                .cursor_pointer()
                .hover(move |this| this.bg(hover))
                .child(
                    Icon::new(repeat_icon)
                        .size(px(small))
                        .text_color(if snapshot.repeat != Repeat::Off {
                            accent
                        } else {
                            white(0.45)
                        }),
                )
                .on_click(move |_, _, _| repeat_player.cycle_repeat()),
        )

        .into_any_element()
}

/// The volume, centered under the transport: the speaker, which mutes, and a
/// slim slider.
fn volume_row(snapshot: &Snapshot, view: &mut AppView, cx: &mut Context<AppView>) -> AnyElement {
    let bounds: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::new(Cell::new(None));
    let down_bounds = bounds.clone();
    let move_bounds = bounds.clone();
    let paint_bounds = bounds;
    let level = snapshot.volume;
    let mute_icon = if level <= 0.0 {
        IconName::VolumeOff
    } else {
        IconName::Volume2
    };
    let mute_label = crate::i18n::tr(view.lang, "Mute");
    let volume_label = crate::i18n::tr(view.lang, "Volume");
    h_flex()
        .w_full()
        .justify_center()
        .gap(px(4.))
        .items_center()
        .child(
            div()
                .id("np-mute")
                .flex()
                .items_center()
                .justify_center()
                .size(px(16.))
                .cursor_pointer()
                .aria_label(mute_label)
                .child(
                    Icon::new(mute_icon)
                        .size(px(16.))
                        .text_color(white(0.7)),
                )
                .on_click(cx.listener(|view, _, _, cx| {
                    let current = view.player.snapshot().volume;
                    let next = if current > 0.0 {
                        view.muted_from = current;
                        0.0
                    } else {
                        view.muted_from.max(0.5)
                    };
                    view.set_volume(next, cx);
                })),
        )
        .child(
            div()
                .id("np-volume")
                .relative()
                .w(px(180.))
                .h(px(16.))
                .flex()
                .items_center()
                .cursor_pointer()
                .aria_label(volume_label)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |view, event: &MouseDownEvent, _, cx| {
                        if let Some(area) = down_bounds.get() {
                            view.set_volume(ratio_at(event.position, area), cx);
                        }
                    }),
                )
                .on_mouse_move(cx.listener(move |view, event: &MouseMoveEvent, _, cx| {
                    if event.dragging() {
                        if let Some(area) = move_bounds.get() {
                            view.set_volume(ratio_at(event.position, area), cx);
                        }
                    }
                }))
                .child(
                    div()
                        .w_full()
                        .h(px(4.))
                        .rounded_full()
                        .bg(white(0.18))
                        .child(
                            div()
                                .h_full()
                                .rounded_full()
                                .bg(white(0.7))
                                .w(relative(level)),
                        ),
                )
                .child(
                    canvas(
                        move |area, _, _| paint_bounds.set(Some(area)),
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top(px(0.))
                    .left(px(0.))
                    .size_full(),
                ),
        )

        .into_any_element()
}

/// Where on a bar a pointer is, 0 to 1.
fn ratio_at(position: Point<Pixels>, area: Bounds<Pixels>) -> f32 {
    let width = f32::from(area.size.width);
    if width <= 0.0 {
        return 0.0;
    }
    ((f32::from(position.x) - f32::from(area.origin.x)) / width).clamp(0.0, 1.0)
}

/// The panes Now Playing has, in MyGo's order, as `npTabs` in
/// `ui_nowplaying.go` lists them: an episode has About and what plays next,
/// a song the words, the stage, what plays next and the wall.
pub(crate) fn panes(episode: bool, comments: bool) -> Vec<(NowPane, &'static str)> {
    let mut tabs = if episode {
        vec![(NowPane::Show, "About"), (NowPane::Queue, "Up Next")]
    } else {
        vec![
            (NowPane::Lyrics, "Lyrics"),
            (NowPane::Stage, "Stage"),
            (NowPane::Queue, "Up Next"),
            (NowPane::Wall, "Wall"),
        ]
    };
    if comments {
        tabs.push((NowPane::Comments, "Comments"));
    }
    tabs
}

/// The tabs over the panes, in the order `panes` gives them, the comments
/// carrying the count of what they hold.
fn pane_tabs(
    episode: bool,
    comments: bool,
    comment_count: i64,
    view: &AppView,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let lang = view.lang;
    let tabs: Vec<(NowPane, String)> = panes(episode, comments)
        .into_iter()
        .map(|(pane, key)| {
            let mut label = view.t(key).to_string();
            if pane == NowPane::Comments && comment_count > 0 {
                label.push(' ');
                label.push_str(&i18n::count_short(lang, comment_count));
            }
            (pane, label)
        })
        .collect();
    let hover = white(0.06);
    h_flex()
        .gap(px(6.))
        .items_center()
        .children(tabs.into_iter().enumerate().map(|(index, (pane, label))| {
            let selected = view.now_pane == pane
                || (pane == NowPane::Stage && view.pending_heavy_stage);
            div()
                .id(("np-tab", index))
                .h(px(NP_TABS_HEIGHT))
                .px(px(14.))
                .flex()
                .items_center()
                .rounded_full()
                .cursor_pointer()
                .when(selected, |tab| tab.bg(white(0.14)))
                .when(!selected, |tab| tab.hover(move |tab| tab.bg(hover)))
                .text_size(px(13.))
                .font_medium()
                .text_color(if selected { white(1.0) } else { white(0.55) })
                .child(label)
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.choose_pane(pane, cx);
                }))
                .into_any_element()
        }))

        .into_any_element()
}

/// What an episode is about, in place of a song's lyrics, as `showPane` in
/// `ui_podcast.go` draws it.
fn show_pane(snapshot: &Snapshot, lang: Language, view: &AppView) -> AnyElement {
    let description = snapshot
        .track
        .as_ref()
        .and_then(|track| track.description.as_deref())
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| i18n::tr(lang, "This episode has no description").to_string());
    // `ui.ScrollView().Key(tr.ID).Style(style.Grow(1), style.Padding(4, 12, 48, 0))`.
    div()
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .child(
            v_flex()
                .id("np-show")
                .size_full()
                .pt(px(4.))
                .pr(px(crate::scrollbar::GUTTER))
                .pb(px(48.))
                .track_scroll(&view.show_scroll)
                .overflow_y_scroll()
                .child(
                    div()
                        .text_size(px(15.))
                        .line_height(px(25.5))
                        .text_color(white(0.75))
                        .child(description),
                ),
        )
        .child(
            crate::scrollbar::vertical(
                "np-show-bar",
                &view.show_scroll,
                crate::scrollbar::BarInsets::default(),
            )
            .on_dark(true),
        )

        .into_any_element()
}

/// The comments of what plays: a box to write one where the source takes
/// them, the list loading a page at a time, and its foot, as `commentsPane`
/// and `commentRow` in `ui_comments.go` draw them.
/// How tall a comment row will draw at `width`, so the comments list can show
/// only the rows in view: a single line plus padding, plus a line for every
/// line its text wraps onto, and one for its age when it has one.
fn comment_height(comment: &jiyin_core::Comment, width: f32) -> f32 {
    let per_line = (width / 15.0).floor().max(8.0);
    let mut lines = 0.0f32;
    for paragraph in comment.text.split('\n') {
        let units: f32 = paragraph
            .chars()
            .map(|ch| if ch.is_ascii() { 0.58 } else { 1.0 })
            .sum();
        lines += (units / per_line).ceil().max(1.0);
    }
    let mut height = 24.0 + 22.0 + 6.0 + lines.max(1.0) * 23.0;
    if comment.time > 0 {
        height += 6.0 + 16.0;
    }
    height + 1.0
}

/// Ends a pull-down gesture once the pointer is released, wherever it is.
fn release_now_pull(view: &mut AppView, window: &Window, cx: &mut Context<AppView>) {
    if view.now_pull_start.take().is_none() && !view.now_held {
        return;
    }
    let held = view.now_held;
    view.now_held = false;
    if held && view.now_playing {
        let height = f32::from(window.viewport_size().height);
        let pull = view.now_pull;
        let velocity = view.now_pull_v;
        if pull > height * 0.2 || (pull > 24.0 && velocity > 700.0) {
            view.now_playing = false;
        }
    }
    view.now_pull_v = 0.0;
    if held {
        view.start_now_animation(cx);
        cx.notify();
    }
}

fn comments_pane(
    view: &mut AppView,
    theme: &Theme,
    lang: Language,
    window: &Window,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let source_index = view.comments.source;
    let source = view.sources.get(source_index);
    let can_post = source.is_some_and(|source| source.can("postComment"));
    let can_like = source.is_some_and(|source| source.can("likeComment"));
    let has_list = !view.comments.list.is_empty();
    let loading = view.comments.loading;
    let loaded = view.comments.loaded;
    let err = view.comments.err.clone();
    let more = view.comments.more;
    let posting = view.comments.posting;
    let mut column = v_flex().flex_1().min_h_0().w_full().pt(px(4.));
    // Always show the comment composer: it belongs to the page even when
    // the current source has no postComment export. The send button is what
    // reflects whether posting is available.
    {
        let draft_empty = view.comment_draft.read(cx).value().trim().is_empty();
        let disabled = draft_empty || posting || !can_post;
        let input = Input::new(&view.comment_draft)
            .appearance(false)
            .bordered(false)
            .focus_bordered(false)
            .w_full()
            .text_size(px(13.5))
            .text_color(white(0.96));
        let field = div()
            .flex_1()
            .min_w_0()
            .h(px(32.))
            .px(px(12.))
            .rounded_full()
            .border_1()
            .border_color(white(0.16))
            .bg(white(0.10))
            .flex()
            .items_center()
            .child(input);
        let send = div()
            .id("comment-post")
            .h(px(32.))
            .px(px(14.))
            .flex_shrink_0()
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(white(0.14))
            .text_color(white(1.0))
            .text_size(px(13.))
            .font_semibold()
            .when(disabled, |button| button.opacity(0.5))
            .when(!disabled, |button| {
                button
                    .cursor_pointer()
                    .hover(|button| button.bg(white(0.22)))
                    .on_click(cx.listener(|view, _, _, cx| view.post_comment(cx)))
            })
            .child(i18n::tr(lang, "Post"));
        column = column.child(
            h_flex()
                .w_full()
                .pb(px(8.))
                .pr(px(8.))
                .gap(px(8.))
                .items_center()
                .child(field)
                .child(send),
        );
    }
    if has_list {
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_millis() as i64)
            .unwrap_or(0);
        // The width the text of a comment wraps into, from the window's own
        // size, so only the rows in view (plus a few either side) are built
        // and asked for avatars: a song with hundreds of comments no longer
        // builds every row on each frame.
        let width = f32::from(window.viewport_size().width);
        let pad_x = ((width - NP_MAX_WIDTH) / 2.).max(72.);
        let side = ((width * 0.36).min(440.)).max(280.);
        let pane_w = (width - 2. * pad_x - side - NP_GAP).max(260.);
        let text_w = (pane_w - 8. - 24. - 34. - 12.).max(160.);
        let heights: Vec<f32> = view
            .comments
            .list
            .iter()
            .map(|comment| comment_height(comment, text_w) + 2.)
            .collect();
        let rows_total: f32 = heights.iter().sum();
        let foot_h = if loading {
            2.0 * (86.0 + 2.0)
        } else if !err.is_empty() || more {
            56.0
        } else {
            48.0
        };
        // The whole scroll's content: top padding, rows, the foot (or
        // skeletons) and the 48 px tail.
        view.comments.estimated_height = 4.0 + rows_total + foot_h + 48.0;
        let scroll_offset = (-f32::from(view.comments.scroll.offset().y)).max(0.0);
        let viewport_h = f32::from(view.comments.scroll.bounds().size.height);
        let viewport_h = if viewport_h > 0.0 { viewport_h } else { 560.0 };
        let overscan = 6;
        let mut visible_start = 0usize;
        let mut visible_end = view.comments.list.len();
        {
            let mut y = 4.0f32;
            let top = (scroll_offset - 140.0).max(0.0);
            let bottom = scroll_offset + viewport_h + 140.0;
            let mut started = false;
            for (index, height) in heights.iter().enumerate() {
                let next = y + *height;
                if !started && next >= top {
                    visible_start = index.saturating_sub(overscan);
                    started = true;
                }
                if next >= bottom {
                    visible_end = (index + 1 + overscan).min(heights.len());
                    break;
                }
                y = next;
            }
            if !started {
                visible_start = heights.len();
                visible_end = heights.len();
            }
        }
        let top_space: f32 = heights[..visible_start].iter().sum();
        let bottom_rows: f32 = heights[visible_end..].iter().sum();
        let mut rows: Vec<AnyElement> = Vec::with_capacity(visible_end - visible_start + 4);
        if visible_start > 0 {
            rows.push(div().w_full().h(px(top_space)).flex_shrink_0().into_any_element());
        }
        for comment in &view.comments.list[visible_start..visible_end] {
            rows.push(comment_row(comment, theme, lang, now_ms, can_like, text_w, cx));
        }
        // Space for the rows below the built ones, so the scrollbar tracks the
        // whole list and scrolling down brings the next rows into view.
        if bottom_rows > 0.0 {
            rows.push(div().w_full().h(px(bottom_rows)).flex_shrink_0().into_any_element());
        }
        if loading {
            rows.extend(crate::skeleton::comments(2, cx.reduce_motion()));
        } else if !err.is_empty() {
            rows.push(
                h_flex()
                    .h(px(56.))
                    .items_center()
                    .justify_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(white(0.55))
                            .child(err.clone()),
                    )
                    .child(comments_pill(
                        "comments-retry",
                        lang,
                        "Retry",
                        cx,
                        |view, cx| view.load_comments(cx),
                    ))
                    .into_any_element(),
            );
        } else if more {
            rows.push(
                div()
                    .h(px(56.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(comments_pill(
                        "comments-more",
                        lang,
                        "Load more",
                        cx,
                        |view, cx| view.load_comments(cx),
                    ))
                    .into_any_element(),
            );
        } else {
            rows.push(
                div()
                    .h(px(48.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.))
                    .text_color(white(0.35))
                    .child(i18n::tr(lang, "That's all the comments"))
                    .into_any_element(),
            );
        }
        column = column.child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .w_full()
                .child(
                    v_flex()
                        .id("np-comments")
                        .size_full()
                        .gap(px(2.))
                        .pt(px(4.))
                        .pr(px(crate::scrollbar::GUTTER))
                        .pb(px(48.))
                        .track_scroll(&view.comments.scroll)
                        .overflow_y_scroll()
                        .children(rows),
                )
                .child(
                    crate::scrollbar::vertical(
                        "np-comments-bar",
                        &view.comments.scroll,
                        crate::scrollbar::BarInsets::default(),
                    )
                    .on_dark(true),
                ),
        );
    } else if loading || (!loaded && err.is_empty()) {
        column = column.child(
            v_flex()
                .id("np-comments-loading")
                .flex_1()
                .min_h_0()
                .w_full()
                .pt(px(4.))
                .pr(px(crate::scrollbar::GUTTER))
                .pb(px(48.))
                .overflow_y_scrollbar()
                .children(crate::skeleton::comments(6, cx.reduce_motion())),
        );
    } else if !err.is_empty() {
        column = column.child(
            v_flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .items_center()
                .justify_center()
                .gap(px(14.))
                .child(
                    div()
                        .text_size(px(15.))
                        .text_color(white(0.5))
                        .child(err.clone()),
                )
                .child(comments_pill(
                    "comments-retry-empty",
                    lang,
                    "Retry",
                    cx,
                    |view, cx| view.load_comments(cx),
                )),
        );
    } else {
        column = column.child(
            v_flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .items_center()
                .justify_center()
                .gap(px(14.))
                .child(
                    Icon::new(IconName::MessageCircle)
                        .size(px(40.))
                        .text_color(white(0.3)),
                )
                .child(
                    div()
                        .text_size(px(17.))
                        .font_semibold()
                        .text_color(white(0.45))
                        .child(i18n::tr(lang, "No comments yet")),
                ),
        );
    }
    column.into_any_element()
}

/// A pill button in the comments pane: Retry, or Load more.
fn comments_pill(
    id: &'static str,
    lang: Language,
    label: &'static str,
    cx: &mut Context<AppView>,
    act: fn(&mut AppView, &mut Context<AppView>),
) -> AnyElement {
    div()
        .id(id)
        .h(px(30.))
        .px(px(14.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .bg(white(0.14))
        .text_color(white(1.0))
        .text_size(px(12.5))
        .font_semibold()
        .cursor_pointer()
        .hover(|button| button.bg(white(0.22)))
        .on_click(cx.listener(move |view, _, _, cx| act(view, cx)))
        .child(i18n::tr(lang, label))

        .into_any_element()
}

/// One comment: who wrote it, what, when, and how many liked it, with a thumb
/// to like it too, as `commentRow` in `ui_comments.go` draws it.
fn comment_row(
    comment: &jiyin_core::Comment,
    theme: &Theme,
    lang: Language,
    now_ms: i64,
    can_like: bool,
    text_width: f32,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let avatar = match comment
        .avatar_url
        .as_deref()
        .filter(|url| !url.is_empty())
    {
        Some(url) => crate::lazy::art(
            format!("comment-{}", comment.id),
            url,
            96,
            crate::lazy::ArtSize::Square(34.),
            |src| img(src).size_full().rounded_full().into_any_element(),
        ),
        None => div()
            .size(px(34.))
            .flex_shrink_0()
            .rounded_full()
            .bg(white(0.1))
            .flex()
            .items_center()
            .justify_center()
            .child(
                Icon::new(IconName::User)
                    .size(px(16.))
                    .text_color(white(0.45)),
            )
            .into_any_element(),
    };
    let liked_color = lighten(theme.primary, 0.35);
    let fg = if comment.liked {
        liked_color
    } else {
        white(0.42)
    };
    let likes = comment.likes;
    let like: Option<AnyElement> = if !can_like && likes <= 0 {
        None
    } else {
        let id = comment.id.clone();
        let hover = white(0.08);
        Some(
            h_flex()
                .id(SharedString::from(format!("comment-like-{}", comment.id)))
                .gap(px(4.))
                .items_center()
                .px(px(6.))
                .py(px(3.))
                .rounded_full()
                .when(can_like, |button| {
                    button
                        .cursor_pointer()
                        .hover(move |button| button.bg(hover))
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.toggle_comment_like(id.clone(), cx);
                        }))
                })
                .when(!can_like, |button| button.opacity(0.6))
                .child(
                    Icon::new(IconName::ThumbsUp)
                        .size(px(13.))
                        .text_color(fg),
                )
                .when(likes > 0, |button| {
                    button.child(
                        div()
                            .text_size(px(12.))
                            .text_color(fg)
                            .child(i18n::count_short(lang, likes)),
                    )
                })
                .into_any_element(),
        )
    };
    h_flex()
        .w_full()
        .min_h(px(comment_height(comment, text_width)))
        .p(px(12.))
        .gap(px(12.))
        .items_start()
        .child(avatar)
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(6.))
                .child(
                    h_flex()
                        .w_full()
                        .gap(px(8.))
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(13.))
                                .font_semibold()
                                .text_color(white(0.6))
                                .child(comment.author.clone()),
                        )
                        .children(like),
                )
                .child(
                    div()
                        .w_full()
                        .text_size(px(15.))
                        .line_height(px(23.))
                        .text_color(white(0.92))
                        .child(comment.text.clone()),
                )
                .when(comment.time > 0, |column| {
                    column.child(
                        div()
                            .text_size(px(11.5))
                            .text_color(white(0.38))
                            .child(i18n::ago(lang, comment.time, now_ms)),
                    )
                }),
        )

        .into_any_element()
}

/// Whether a stream is lossless, as `isLossless` in `ui_nowplaying.go` asks:
/// what its source says it is, or a format that has no loss to speak of.
fn is_lossless(stream: Option<&jiyin_core::Stream>) -> bool {
    stream.is_some_and(|stream| {
        stream.quality.as_deref() == Some("lossless")
            || stream.kind == "flac"
            || stream.kind == "wav"
    })
}

/// Marks a lossless stream, as it plays, as `qualityBadge` in
/// `ui_nowplaying.go` draws it.
fn quality_badge(lang: Language) -> AnyElement {
    let gold = Hsla::from(Rgba {
        r: 0xf5 as f32 / 255.0,
        g: 0xd5 as f32 / 255.0,
        b: 0x8a as f32 / 255.0,
        a: 1.0,
    });
    div()
        .px(px(6.))
        .py(px(1.))
        .rounded(px(4.))
        .border_1()
        .border_color(gold.opacity(0.55))
        .text_size(px(9.5))
        .font_weight(FontWeight::EXTRA_BOLD)
        .text_color(gold)
        .child(i18n::tr(lang, "Lossless"))

        .into_any_element()
}

/// The chip over what plays while the radio is on: the station's name, which
/// a click leaves, as `radioChip` in `ui_nowplaying.go` draws it.
fn radio_chip(snapshot: &Snapshot, lang: Language, cx: &mut Context<AppView>) -> AnyElement {
    let label = crate::radio_parts(&snapshot.radio)
        .map(|(_, _, label)| label.to_string())
        .unwrap_or_default();
    let leave = i18n::leave_radio(lang, &label);
    v_flex()
        .w_full()
        .items_start()
        .child(
            h_flex()
                .id("radio-chip")
                .aria_label(leave)
                .mb(px(2.))
                .px(px(8.))
                .py(px(3.))
                .gap(px(5.))
                .items_center()
                .rounded_full()
                .cursor_pointer()
                .text_color(white(0.65))
                .hover(|chip| chip.bg(white(0.12)).text_color(white(0.9)))
                .on_click(cx.listener(|view, _, _, cx| view.exit_radio(cx)))
                .child(Icon::new(IconName::Radio).size(px(12.)))
                .child(
                    div()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(label),
                )
                .child(Icon::new(IconName::X).size(px(11.))),
        )

        .into_any_element()
}

/// The words, all of them, scrolling under the tabs: the line sung lit, the
/// rest dim, a click on one seeking to it.
fn lyrics_pane(
    view: &mut AppView,
    snapshot: &Snapshot,
    lang: Language,
    height: f32,
    window: &Window,
    cx: &mut Context<AppView>,
) -> AnyElement {
    // A quiet part gives the pane to a hot comment, as `quietComment` in
    // `ui_quiet.go` does.
    if let Some(comment) = snapshot.track.as_ref().and_then(|track| {
        view.quiet_comment(
            track,
            snapshot.lyrics.as_ref().map(|lines| lines.as_slice()),
            snapshot.lyrics_loaded,
            snapshot.position,
        )
    }) {
        return v_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .pt(px(24.))
            .pr(px(8.))
            .child(quiet_card(&comment, lang, 22., 640., cx))
            .into_any_element();
    }
    // While the lyrics are on their way, the lines stand in as blocks.
    if snapshot.track.is_some() && !snapshot.lyrics_loaded {
        return crate::skeleton::lyrics(cx.reduce_motion());
    }
    let Some(lines) = snapshot.lyrics.clone() else {
        return message(i18n::tr(lang, "Lyrics will show here."));
    };
    if lines.is_empty() {
        return message(i18n::tr(lang, "No lyrics. Enjoy the music."));
    }
    let at = usize::try_from(jiyin_lyrics::index(&lines, snapshot.position)).ok();
    // A new song starts its words over.
    let key = snapshot
        .track
        .as_ref()
        .map(|track| format!("{}\0{}", track.source.clone().unwrap_or_default(), track.id))
        .unwrap_or_default();
    if view.now_lyric_track != key {
        view.now_lyric_track = key;
        view.now_lyric_at = None;
        view.now_lyric_target = None;
        view.now_scroll.set_offset(Point {
            x: px(0.),
            y: px(0.),
        });
    }
    let player = view.player.clone();
    let lyric_font = crate::fonts::lyrics();
    let rows: Vec<AnyElement> = lines
        .iter()
        .enumerate()
        .map(|(index, line)| {
            lyric_line(
                line,
                index,
                Some(index) == at,
                snapshot.position,
                &player,
                &lyric_font,
            )
        })
        .collect();
    // The lines are the scroll's own children, so it knows where each of
    // them lies, and can bring the one sung down.
    let scroll = v_flex()
        .id("np-lyrics")
        .size_full()
        .gap(px(6.))
        .overflow_y_scroll()
        .track_scroll(&view.now_scroll)
        .pr(px(crate::scrollbar::GUTTER))
        .pb(px(height * 0.5))
        .children(rows);
    // Bring the line sung a third of the way down, once it changed.
    if let Some(at) = at {
        if view.now_lyric_at != Some(at) {
            let bounds = view.now_scroll.bounds();
            if bounds.size.height > px(0.) {
                match view.now_scroll.bounds_for_item(at) {
                    Some(item) => {
                        let base = view.now_scroll.offset();
                        let max = view.now_scroll.max_offset().y;
                        // Both bounds and the item already carry the scroll offset, so their
                        // difference is where the line lies inside the scrolled
                        // content. Pull it up to a third of the way down the pane.
                        let top = item.origin.y - bounds.origin.y;
                        let y = (bounds.size.height * 0.3 - top).max(-max).min(px(0.));
                        if cx.reduce_motion() || !snapshot.playing {
                            view.now_scroll.set_offset(Point { x: base.x, y });
                            view.now_lyric_target = None;
                        } else {
                            view.now_lyric_target = Some(y.as_f32());
                            cx.notify();
                        }
                        view.now_lyric_at = Some(at);
                    }
                    // The lines are not laid out yet: the next frame finds
                    // where the one sung lies.
                    None => cx.defer_in(window, |_, _, cx| cx.notify()),
                }
            }
        }
    } else {
        view.now_lyric_at = None;
        view.now_lyric_target = None;
    }
    div()
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .child(scroll)
        .child(
            crate::scrollbar::vertical(
                "np-lyrics-bar",
                &view.now_scroll,
                crate::scrollbar::BarInsets::default(),
            )
            .on_dark(true),
        )

        .into_any_element()
}

/// One line of the words: sung lit and large, the rest dim, with its
/// translation under it.
fn lyric_line(
    line: &Line,
    index: usize,
    singing: bool,
    position: Duration,
    player: &Player,
    font: &crate::fonts::Choice,
) -> AnyElement {
    let seek_player = player.clone();
    let at = line.at;
    // The line being sung lights its words one by one as each is reached, as
    // `lyricsPane` in `ui_nowplaying.go` fills them in steps of a twentieth.
    let text: AnyElement = if singing && !line.words.is_empty() {
        let words: Vec<AnyElement> = line
            .words
            .iter()
            .map(|word| {
                let span = word
                    .end
                    .saturating_sub(word.start)
                    .as_secs_f32()
                    .max(0.05);
                let lit = ((position.as_secs_f64() - word.start.as_secs_f64()) as f32 / span)
                    .clamp(0.0, 1.0);
                let lit = (lit * 20.0).round() / 20.0;
                let alpha = 0.38 + 0.62 * lit;
                div()
                    .text_size(px(30.))
                    .when(!font.family.is_empty(), |d| d.font_family(font.family.clone()))
                    .font_weight(font.font_weight())
                    .line_height(px(37.5))
                    .text_color(white(alpha))
                    .child(word.text.clone())
                    .into_any_element()
            })
            .collect();
        h_flex()
            .w_full()
            .flex_wrap()
            .items_start()
            .children(words)
            .into_any_element()
    } else {
        div()
            .w_full()
            .text_size(px(30.))
            .when(!font.family.is_empty(), |d| d.font_family(font.family.clone()))
            .font_weight(font.font_weight())
            .line_height(px(37.5))
            .text_color(if singing { white(1.0) } else { white(0.28) })
            .child(line.text.clone())
            .into_any_element()
    };
    v_flex()
        .id(("np-lyric", index))
        .w_full()
        .px(px(12.))
        .py(px(10.))
        .gap(px(6.))
        .rounded(px(12.))
        .cursor_pointer()
        .hover(move |line| line.bg(white(0.06)))
        .child(text)
        .children((!line.translation.is_empty()).then(|| {
            div()
                .w_full()
                .text_size(px(17.))
                .when(!font.family.is_empty(), |d| d.font_family(font.family.clone()))
                .font_weight(font.font_weight())
                .text_color(white(0.7))
                .child(line.translation.clone())
        }))
        .on_click(move |_, _, _| seek_player.seek(at))

        .into_any_element()
}

/// What Now Playing says with no words to show.
fn message(text: &'static str) -> AnyElement {
    v_flex()
        .flex_1()
        .w_full()
        .items_center()
        .justify_center()
        .child(
            div()
                .text_size(px(24.))
                .font_bold()
                .text_color(white(0.4))
                .child(text.to_string()),
        )

        .into_any_element()
}

/// The stage: the words over the whole pane, a line at a time as MyGo shows
/// them, the translation and the line coming next along the foot, and the
/// slim bar under them. A quiet part gives the words' place to a hot comment.
fn stage(
    view: &mut AppView,
    snapshot: &Snapshot,
    player: &Player,
    theme: &Theme,
    lang: Language,
    width: f32,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let style = view.settings.stage_style;
    let sparks = view.settings.stage_sparks;
    let accent = lighten(theme.primary, 0.3);
    let heavy = view.folia_stage_active();
    let words = if heavy {
        // The real Folia WebView2 host fills the whole window behind this
        // transparent window; only the native Now Playing chrome above it is
        // drawn here, so there is no inner viewport cut-out or feather mask.
        div().flex_1().min_h_0().w_full().into_any_element()
    } else {
        let quiet = snapshot.track.as_ref().and_then(|track| {
            view.quiet_comment(
                track,
                snapshot.lyrics.as_ref().map(|lines| lines.as_slice()),
                snapshot.lyrics_loaded,
                snapshot.position,
            )
        });
        match quiet {
            Some(comment) => {
                let size = (width * 0.045).clamp(36., 64.);
                let text = (size * 0.55).clamp(24., 34.);
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .items_center()
                    .justify_center()
                    .px(px(48.))
                    .child(quiet_card(&comment, lang, text, (width * 0.6).min(760.), cx))
                    .into_any_element()
            }
            // 与 v0.1.0 备份一致：轻型舞台只用内置歌词编排 + 底部细条。
            None => stage_words(
                snapshot,
                lang,
                width,
                style,
                sparks,
                accent,
                cx.reduce_motion(),
                StageTune::default(),
            )
            .into_any_element(),
        }
    };
    v_flex()
        .flex_1()
        .min_h_0()
        .w_full()
        .child(words)
        .child(stage_bar(view, snapshot, player, theme, cx))
        .into_any_element()
}

/// Small pill on the player stage that always says what the mounted heavy
/// stage is doing: loading, mounted, or why it failed with a retry action.
fn heavy_status_badge(
    status: StageStatus,
    error: String,
    lang: Language,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let zh = lang == Language::Chinese;
    let (label, dot) = match status {
        StageStatus::Loading => (
            if zh { "重型舞台 · 加载中…" } else { "Heavy stage · Loading…" }.to_string(),
            Hsla::from(Rgba { r: 1.0, g: 0.78, b: 0.32, a: 1.0 }),
        ),
        StageStatus::Mounted => (
            if zh { "重型舞台 · 已挂载" } else { "Heavy stage · Mounted" }.to_string(),
            Hsla::from(Rgba { r: 0.42, g: 0.92, b: 0.58, a: 1.0 }),
        ),
        StageStatus::Failed => {
            let reason = if error.is_empty() {
                if zh { "未知错误" } else { "unknown error" }.to_string()
            } else {
                error
            };
            (
                if zh {
                    format!("重型舞台挂载失败：{reason} · 点击重试")
                } else {
                    format!("Heavy stage failed: {reason} · Click to retry")
                },
                Hsla::from(Rgba { r: 1.0, g: 0.42, b: 0.42, a: 1.0 }),
            )
        }
        StageStatus::Unmounted => (
            if zh { "重型舞台 · 未挂载" } else { "Heavy stage · Unmounted" }.to_string(),
            white(0.45),
        ),
    };
    let mut pill = h_flex()
        .id("heavy-status-badge")
        .absolute()
        .top(px(40.))
        .right(px(14.))
        .gap(px(6.))
        .items_center()
        .px(px(9.))
        .py(px(4.))
        .rounded_full()
        .bg(rgba(0x00000099))
        .border(px(1.))
        .border_color(white(0.14))
        .child(div().size(px(6.)).rounded_full().bg(dot))
        .child(
            div()
                .text_size(px(11.))
                .text_color(white(0.82))
                .child(label),
        );
    if status == StageStatus::Failed {
        pill = pill
            .cursor_pointer()
            .hover(|p| p.bg(rgba(0x000000CC)))
            .on_click(cx.listener(|view, _, _, cx| {
                // Drop the failed host so the next sync mounts a fresh one.
                view.stage_host.unmount();
                view.stage_host.ensure(Some(StageLayers::ALL), 30);
                cx.notify();
            }));
    }
    pill.into_any_element()
}

/// Heavy player stage: the same lyric choreography drawn over a mounted
/// effect runtime. Three real layers, painted in order:
///   background -> soft hue-cycling light orbs (the heavy background)
///   ornament  -> drifting spark field + beat pulse rings
///   lyrics    -> the stage_words choreography on top
fn heavy_stage_words(
    snapshot: &Snapshot,
    lang: Language,
    width: f32,
    style: StageStyle,
    sparks: bool,
    accent: Hsla,
    frame: StageFrame,
    motion: bool,
) -> Div {
    let base_hue = accent.h;
    let ornament = heavy_layer_canvas(frame, base_hue, StageLayers::ORNAMENT);
    let words = stage_words(snapshot, lang, width, style, sparks, accent, motion, StageTune::default());
    v_flex()
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .child(ornament)
        .child(words)
}

/// Folia-adapted heavy stage: one of 19 built-in lyric performance styles
/// (ornament + choreography + size/speed/intensity tuning) rendered natively
/// on top of the 3D layer runtime. Every style has its own recognisable
/// ornament language, adapted from Folia's local performance presets.
fn soft_stage_blob(window: &mut Window, cx: f32, cy: f32, radius: f32, col: Hsla) {
    paint_soft_blob(window, cx, cy, radius, col.h * 360.0, col.s, col.a);
}
fn heavy_folia_stage(
    view: &AppView,
    snapshot: &Snapshot,
    lang: Language,
    width: f32,
    accent: Hsla,
    frame: StageFrame,
    motion: bool,
) -> Div {
    let f = &view.settings.floating;
    let id = f.heavy_stage_lyrics_style.as_str();
    let p = |key: &str| hv_get(&f.heavy_stage_params, id, key);
    let scale = (f.heavy_stage_scale * p("scale")).clamp(0.5, 2.4);
    let speed = (f.heavy_stage_motion * p("speed")).clamp(0.1, 3.5);
    let intensity = (f.heavy_stage_intensity * p("glow")).clamp(0.0, 3.0);
    let motion_amount = p("motion_amount").clamp(0.0, 2.5);
    let decor_opacity = p("decor_opacity").clamp(0.0, 1.0);
    let show_decor = p("show_decor") > 0.5;
    let text_opacity = p("text_opacity").clamp(0.1, 1.0);
    let width_ratio = p("width_ratio").clamp(0.35, 1.0);
    let bg_dim = p("bg_dim").clamp(0.0, 0.9);
    let show_neighbors = p("show_neighbors") > 0.5;
    let time = frame.time * speed + if motion { 0.0 } else { 12.0 };
    let energy = frame.energy.clamp(0.0, 1.0);
    let zh = lang == Language::Chinese;
    let stage = crate::fonts::stage();
    let font_family = if f.heavy_stage_font.trim().is_empty() {
        stage.family
    } else {
        SharedString::from(f.heavy_stage_font.trim().to_string())
    };
    let accent = accent;
    let style_id = id.to_string();
    // Per-mode Folia tunables captured into the ornament painter.
    let float_amp = p("float_amp").clamp(0.0, 2.0);
    let word_spacing = p("word_spacing").clamp(0.0, 2.0);
    let lean = p("lean").clamp(0.0, 1.0);
    let ribbons = p("ribbons").clamp(1.0, 10.0);
    let stair_rows = p("rows").clamp(3.0, 16.0);
    let plumes = p("plumes").clamp(3.0, 18.0);
    let dabs = p("dabs").clamp(4.0, 40.0);
    let cl_radius = p("radius_scale").clamp(0.5, 1.8);
    let cl_tilt = p("tilt_deg").to_radians();
    let cl_axis = p("axis_line") > 0.5;
    let cl_pos_x = p("position_x").clamp(-0.4, 0.4);
    let cl_pos_y = p("position_y").clamp(-0.4, 0.4);
    let ring_radius = p("ring_radius").clamp(0.1, 0.5);
    let show_ring = p("show_ring") > 0.5;
    let show_frame = p("show_frame") > 0.5;
    let floor_height = p("floor_height").clamp(0.45, 0.9);
    let pixel_density = p("pixel_density").clamp(0.4, 2.0);
    let beat_pulse = p("beat_pulse").clamp(0.0, 2.0);
    let sonnet_guide = p("guide") > 0.5;
    let sonnet_bg_mg = p("bg_mg") > 0.5;
    let sonnet_giant = p("giant_text") > 0.5;
    let sonnet_frame = p("outer_frame").round() as i32;
    let sonnet_mg_density = p("mg_density").clamp(0.0, 2.0);
    let tempera_blocks = p("blocks") > 0.5;
    let tempera_decor = p("decor") > 0.5;
    let tempera_marks = p("corner_marks") > 0.5;
    let tempera_color = p("color_mode").round() as i32;
    let flourishes = p("flourishes").clamp(1.0, 6.0);
    let lumiere_light = p("light_intensity").clamp(0.0, 2.0);
    let lumiere_motes = p("mote_amount").clamp(0.0, 2.0);
    let lumiere_fog = p("fog_density").clamp(0.0, 2.0);
    let lumiere_bloom = p("bloom").clamp(0.0, 2.0);
    let hanabi_bursts = p("bursts").clamp(1.0, 8.0) as usize;
    let hanabi_sparks = p("sparks").clamp(6.0, 36.0) as usize;
    let hanabi_gravity = p("gravity").clamp(0.0, 2.0);
    let hanabi_sparkle = p("sparkle").clamp(0.0, 1.0);
    let hanabi_color = p("color_mode").round() as i32;
    let machi_signs = p("signs").clamp(2.0, 14.0) as usize;
    let machi_neon = p("neon").clamp(0.0, 2.0);
    let machi_flicker = p("flicker").clamp(0.0, 1.0);
    let machi_rain = p("rain").clamp(0.0, 1.0);
    let machi_reflect = p("reflections") > 0.5;
    let meta_count = p("geo_count").clamp(1.0, 6.0) as usize;
    let meta_width = p("line_width").clamp(0.8, 6.0);
    let meta_fill = p("fill").clamp(0.0, 1.0);
    let meta_orbit = p("orbit").clamp(0.0, 2.0);
    let meta_arrow = p("arrow_speed").clamp(0.0, 2.0);
    let meta_minimal = p("minimal") > 0.5;
    let neb_fog = p("fog_density").clamp(0.0, 2.0);
    let neb_rain = p("rain").clamp(0.0, 1.0);
    let neb_drop = p("drop_len").clamp(0.2, 2.0);
    let neb_wind = p("wind").clamp(-1.0, 1.0);
    let neb_doodles = p("doodles").clamp(0.0, 1.0);
    let neb_color_mono = p("monochrome") > 0.5;
    let bubbles_n = p("bubbles").clamp(2.0, 10.0) as usize;
    let cappella_emo = p("emo_messages") > 0.5;
    let pend_wheel_x = p("wheel_x").clamp(-0.4, 0.4);
    let pend_wheel_y = p("wheel_y").clamp(0.2, 0.8);
    let pend_gear = p("gear_decor").round() as i32;
    let pend_line_glow = p("line_glow") > 0.5;
    let pend_mirror = p("mirror") > 0.5;
    let pend_arc_r = p("arc_radius").clamp(0.2, 0.55);
    let fume_bg_op = p("bg_object_opacity").clamp(0.0, 1.0);
    let diorama_particles = (p("particle_density").clamp(80.0, 900.0) / 40.0) as usize;
    let diorama_geo = p("geometry_vis").clamp(0.0, 1.0);
    // Round 12: remaining Folia per-style parameters, evaluated once here
    // because the paint closure must be `'static` and cannot borrow `p`.
    let sonnet_only_text = p("only_text") > 0.5;
    let sonnet_transitions = p("transitions") > 0.5;
    let decor_enabled = show_decor && !(id == "sonnet" && sonnet_only_text);
    let sonnet_camera = p("camera").clamp(0.0, 2.0);
    let sonnet_fixed_geo = p("fixed_geo") > 0.5;
    let sonnet_post_grain = p("post_grain").clamp(0.0, 1.0);
    let sonnet_texture_res = p("texture_res").clamp(0.0, 2.0);
    let tune_character = p("character").round() as i32;
    let tune_scene = p("scene").round() as i32;
    let still_ring_speed = p("ring_speed").clamp(0.0, 3.0);
    let still_minimal = p("minimal").clamp(0.0, 1.0);
    let tempera_camera = p("camera").clamp(0.0, 2.0);
    let tempera_stretch = p("stretch").clamp(0.0, 1.0);
    let tempera_dof = p("dof").clamp(0.0, 1.0);
    let tempera_depth_pan = p("depth_pan").clamp(0.0, 1.0);
    let tempera_glyph_depth = p("glyph_depth").clamp(0.0, 1.0);
    let fume_print = p("print_symbols") > 0.5;
    let fume_geom = p("geometric_bg") > 0.5;
    let fume_cam_speed = p("camera_speed").clamp(0.0, 2.0);
    let fume_cam_mode = p("camera_mode").round() as i32;
    let fume_hero_scale = p("hero_scale").clamp(0.5, 1.8);
    let cl_ring_trans = p("ring_translation") > 0.5;
    let cl_trans_scale = p("translation_scale").clamp(0.5, 1.8);
    let monet_portrait_x = p("portrait_x").clamp(-0.4, 0.4);
    let monet_portrait_source = p("portrait_source").round() as i32;
    let monet_portrait_style = p("portrait_style").round() as i32;
    let monet_mirror = p("mirror") > 0.5;
    let monet_show_av = p("show_av") > 0.5;
    let monet_audio_style = p("audio_style").round() as i32;
    let pend_arc_angle = p("arc_angle").clamp(30.0, 240.0);
    let pend_snappiness = p("tick_snappiness").clamp(0.0, 1.0);
    let pend_active_scale = p("active_scale").clamp(0.6, 1.6);
    let pend_center_grad = p("center_gradient") > 0.5;
    let pend_cover_face = p("cover_face") > 0.5;
    let pend_tilt = p("tilt_deg").to_radians();
    let pend_parallax = p("parallax").clamp(0.0, 2.0);
    let cap_emoji_pack = p("emoji_pack").round() as i32;
    let cap_avatar = p("avatar").round() as i32;
    let diorama_cam_speed = p("camera_speed").clamp(0.0, 2.0);
    let diorama_motion = p("motion").clamp(0.0, 2.0);
    let diorama_audio = p("audio_react").clamp(0.0, 2.0);
    let diorama_p_scale = p("particle_scale").clamp(0.3, 2.0);
    let diorama_p_glow = p("particle_glow") > 0.5;
    let diorama_p_glow_int = p("particle_glow_int").clamp(0.0, 2.0);
    let diorama_show_p = p("show_particles") > 0.5;
    let diorama_scene_glow = p("scene_glow") > 0.5;
    let cadenza_motion = p("motion").clamp(0.0, 2.0);
    let cadenza_beam = p("beam").clamp(0.0, 2.0);
    let cadenza_font_scale = p("font_scale").clamp(0.7, 1.6);
    let lumiere_audio = p("audio_response").clamp(0.0, 2.0);
    let lumiere_dark = p("dark_field").clamp(0.0, 1.0);
    let lumiere_unlit = p("unlit_opacity").clamp(0.0, 1.0);
    let lumiere_window = p("window_neighbors") > 0.5;
    let lumiere_line_art = p("line_art") > 0.5;
    let lumiere_front = p("front_bokeh") > 0.5;
    let lumiere_trails = p("trails") > 0.5;
    let lumiere_frame = p("overlay_frame") > 0.5;
    let hanabi_trail = p("trail_len").clamp(0.0, 1.0);
    let hanabi_rings = p("show_rings") > 0.5;
    let machi_azimuth = p("camera_azimuth").to_radians();
    let machi_elevation = p("camera_elevation").to_radians();
    let machi_zoom = p("zoom").clamp(0.6, 1.8);
    let meta_gravity = p("gravity").clamp(0.0, 2.0);
    let neb_doodle_size = p("doodle_size").clamp(0.3, 2.0);
    let ornament = canvas(
        |_, _, _| {},
        move |area, _, window, _| {
            let w = f32::from(area.size.width);
            let h = f32::from(area.size.height);
            let ox = f32::from(area.origin.x);
            let oy = f32::from(area.origin.y);
            if w < 10.0 || h < 10.0 {
                return;
            }
            if !decor_enabled {
                return;
            }
            let cx = ox + w * 0.5;
            let cy = oy + h * 0.46;
            let tint = |d: f32, a: f32| -> Hsla {
                Hsla { h: (accent.h + d).rem_euclid(1.0), s: accent.s.clamp(0.35, 0.8), l: 0.62, a }
            };
            let rect = |x: f32, y: f32, rw: f32, rh: f32| -> Bounds<Pixels> {
                Bounds::new(point(px(x), px(y)), size(px(rw), px(rh)))
            };
            let beat = (0.75 + 0.25 * energy) * (0.7 + 0.3 * beat_pulse).clamp(0.3, 1.8);
            match style_id.as_str() {
                "sonnet" => {
                    // Printed sonnet: thin double rules and floating commas.
                    let m = w.min(h) * 0.07;
                    if sonnet_frame > 0 {
                        for i in 0..sonnet_frame.clamp(1, 4) {
                            let col = tint(0.0, 0.16 * intensity.min(1.3));
                            let off = i as f32 * 5.0;
                            window.paint_quad(fill(rect(ox + m + off, oy + m + off, w - 2.0 * (m + off), 1.0), col));
                            window.paint_quad(fill(rect(ox + m + off, oy + h - m - off, w - 2.0 * (m + off), 1.0), col));
                            window.paint_quad(fill(rect(ox + m + off, oy + m + off, 1.0, h - 2.0 * (m + off)), col));
                            window.paint_quad(fill(rect(ox + w - m - off, oy + m + off, 1.0, h - 2.0 * (m + off)), col));
                        }
                    }
                    if !sonnet_bg_mg {
                        // Only-text still supports the paper grain overlay.
                        if sonnet_post_grain > 0.01 {
                            for i in 0..((70.0 * sonnet_post_grain) as i32) {
                                let gx = ox + ((i as f32 * 0.618 + 0.11) % 1.0) * w;
                                let gy = oy + ((i as f32 * 0.381 + 0.23) % 1.0) * h;
                                window.paint_quad(fill(rect(gx, gy, 1.6, 1.6), tint(0.0, 0.10 * sonnet_post_grain)));
                            }
                        }
                        return;
                    }
                    let mote_t = if sonnet_fixed_geo { (time * 0.5).floor() / 0.5 } else { time };
                    let cam_phase = mote_t * 0.24 * sonnet_camera;
                    for i in 0..(if sonnet_guide { 4 } else { 0 }) {
                        let col = tint(0.0, 0.16 * intensity.min(1.3));
                        let off = i as f32 * 5.0;
                        window.paint_quad(fill(rect(ox + m + off, oy + m + off, w - 2.0 * (m + off), 1.0), col));
                        window.paint_quad(fill(rect(ox + m + off, oy + h - m - off, w - 2.0 * (m + off), 1.0), col));
                        window.paint_quad(fill(rect(ox + m + off, oy + m + off, 1.0, h - 2.0 * (m + off)), col));
                        window.paint_quad(fill(rect(ox + w - m - off, oy + m + off, 1.0, h - 2.0 * (m + off)), col));
                    }
                    let tex_k = 0.45 + 0.55 * sonnet_texture_res.max(0.15);
                    for i in 0..((14.0 * sonnet_mg_density * tex_k + if sonnet_giant { 6.0 } else { 0.0 }) as usize) {
                        let fx = ox + m + 20.0 + ((i * 97) % 100) as f32 / 100.0 * (w - 2.0 * m - 40.0) + (cam_phase + i as f32 * 0.21).sin() * 14.0 * sonnet_camera;
                        let fy = oy + m + 16.0 + ((i * 53 + 17) % 100) as f32 / 100.0 * (h - 2.0 * m - 32.0);
                        paint_circle(window, fx, fy + (mote_t * 0.3).sin() * 4.0, 1.4 + (i % 3) as f32 * 0.4, tint(0.05 * i as f32, 0.22));
                    }
                    if sonnet_post_grain > 0.01 {
                        for i in 0..((90.0 * sonnet_post_grain) as i32) {
                            let gx = ox + ((i as f32 * 0.618 + 0.07) % 1.0) * w;
                            let gy = oy + ((i as f32 * 0.381 + 0.19) % 1.0) * h;
                            window.paint_quad(fill(rect(gx, gy, 1.6, 1.6), tint(0.0, 0.10 * sonnet_post_grain)));
                        }
                    }
                }
                "tune" => {
                    // 8-bit night drive: pixel stars + little synth wave floor.
                    let scene_shift = match tune_scene {
                        1 => 0.06, // sunset
                        2 => 0.16, // gold horizon
                        3 => 0.52, // cyan night
                        _ => 0.0,
                    };
                    for i in 0..((36.0 * pixel_density) as usize) {
                        let sx = ox + ((i * 61) % 101) as f32 / 100.0 * w;
                        let sy = oy + ((i * 37) % 61) as f32 / 100.0 * h * 0.62;
                        let tw = 0.35 + 0.65 * (time * 2.0 + i as f32).sin().abs();
                        window.paint_quad(fill(rect(sx, sy, 2.2 + (i % 3) as f32, 2.2 + (i % 3) as f32), tint(scene_shift + 0.03 * (i % 10) as f32, 0.5 * tw)));
                    }
                    let floor = oy + h * floor_height;
                    for i in 0..40 {
                        let bx = ox + i as f32 / 40.0 * w;
                        let bh = 10.0 + 26.0 * ((i as f32 * 0.55 + time * 2.1).sin().abs() + energy * 0.7);
                        let c = tint(scene_shift + i as f32 / 40.0 * 0.35, 0.30 * intensity.min(1.3));
                        window.paint_quad(fill(rect(bx + 2.0, floor - bh * 0.5, w / 40.0 - 4.0, bh), Hsla { a: c.a, s: 0.75, l: 0.58, h: c.h }));
                    }
                    window.paint_quad(fill(rect(ox, floor + 18.0, w, 1.0), white(0.12)));
                    if tune_character > 0 {
                        // Blocky companion sprite standing on the horizon.
                        let px_sz = 7.0;
                        let bx = ox + w * 0.76;
                        let by = floor - 8.0 * px_sz;
                        let bob = (time * 3.0).sin().abs() * px_sz * 0.5;
                        let body_col = tint(scene_shift + 0.10, 0.55 * intensity.min(1.4));
                        let head_col = tint(scene_shift + 0.18, 0.65 * intensity.min(1.4));
                        for row in 0..8 {
                            for col in 0..4 {
                                let head = row < 3;
                                let ear = head && ((row == 0) && (col == 0 || col == 3) && matches!(tune_character, 1 | 3));
                                let horn = head && ((row <= 1) && (col == 0 || col == 3) && tune_character == 2);
                                if head && !ear && !horn && !(row >= 1 && col <= 2) {
                                    continue;
                                }
                                if !head && tune_character == 4 && (col == 1 || col == 2) && row > 5 {
                                    continue;
                                }
                                let c = if head || ear || horn { head_col } else { body_col };
                                window.paint_quad(fill(rect(bx + col as f32 * px_sz, by + row as f32 * px_sz - bob, px_sz - 0.8, px_sz - 0.8), c));
                            }
                        }
                    }
                }
                "still" => {
                    // Frame-in-a-moment: quiet central halo and one slow ring.
                    soft_stage_blob(window, cx, cy, w.min(h) * 0.34, tint(0.0, 0.10 * intensity.min(1.5) * beat * (1.0 - 0.75 * still_minimal)));
                    if show_frame {
                        let fw = 1.0 + still_minimal * 1.2;
                        let fa = 0.10 * (1.0 - 0.45 * still_minimal);
                        window.paint_quad(fill(rect(ox + 28.0, oy + 28.0, w - 56.0, fw), tint(0.0, fa)));
                        window.paint_quad(fill(rect(ox + 28.0, oy + h - 28.0, w - 56.0, fw), tint(0.0, fa)));
                    }
                    if show_ring {
                        let spd = if still_ring_speed < 0.05 { 0.0 } else { still_ring_speed };
                        let r = w.min(h) * (ring_radius + 0.012 * (time * 0.6 * spd).sin());
                        for i in 0..48 {
                            let a = i as f32 / 48.0 * std::f32::consts::TAU + time * 0.08 * spd;
                            paint_circle(window, cx + r * a.cos(), cy + r * a.sin(), 1.2, tint(0.0, 0.18 * (1.0 - 0.55 * still_minimal)));
                        }
                    }
                }
                "tempera" => {
                    // Painted collage: broad translucent paper strokes at edges.
                    let cam_x = (time * 0.12 * tempera_camera).sin() * 48.0 * tempera_camera;
                    for i in 0..(if tempera_blocks { 7 } else { 0 }) {
                        let k = i as f32;
                        let layer = (k / 6.0 - 0.5) * tempera_depth_pan;
                        let cam_k = 1.0 + layer * 0.35;
                        let bx = ox + w * (0.05 + (k * 0.137 + 0.03 * (time * 0.25 + k).sin()).rem_euclid(0.9)) + cam_x * cam_k + layer * 40.0 * (time * 0.15).sin();
                        let by = oy + h * (0.08 + (k * 0.193).fract() * 0.8) - layer * 26.0;
                        let bw = (70.0 + (i % 3) as f32 * 46.0) * (1.0 + 0.22 * layer);
                        let bh = (18.0 + (i % 4) as f32 * 9.0) * (1.0 + 0.18 * layer);
                        let dof_k = 1.0 - 0.30 * tempera_dof;
                        let c = tint(if tempera_color == 1 { 0.0 } else { k * 0.11 }, 0.13 * intensity.min(1.4) * dof_k);
                        if tempera_dof > 0.01 {
                            soft_stage_blob(window, bx + bw * 0.5, by + bh * 0.5, (bw + bh) * (0.28 + 0.35 * tempera_dof), tint(if tempera_color == 1 { 0.0 } else { k * 0.11 }, c.a * 1.4));
                        }
                        window.paint_quad(fill(rect(bx, by, bw, bh), c));
                        window.paint_quad(fill(rect(bx + 8.0, by + 7.0, bw - 16.0, 2.0), Hsla { a: c.a * 0.8 * (1.0 - 0.5 * tempera_dof), l: 0.8, s: 0.4, h: c.h }));
                    }
                    if tempera_decor {
                        soft_stage_blob(window, cx, cy, w.min(h) * (0.30 + 0.08 * tempera_dof), tint(0.08, 0.10 * beat));
                    }
                    if tempera_marks {
                        for i in 0..6 {
                            let k = i as f32;
                            // Depth cue: nearer marks read brighter / thicker.
                            let dep = 1.0 - tempera_glyph_depth * 0.55 * (1.0 - k / 5.0);
                            let thick = 2.0 + tempera_glyph_depth * (k / 5.0) * 2.5;
                            window.paint_quad(fill(rect(ox + 26.0 + k * 12.0, oy + 26.0, 7.0, thick), tint(0.1 * k, 0.22 * dep)));
                            window.paint_quad(fill(rect(ox + w - 26.0 - k * 12.0, oy + h - 28.0, 7.0, thick), tint(0.1 * k, 0.22 * dep)));
                        }
                        if tempera_glyph_depth > 0.05 {
                            for i in 0..9 {
                                let k = i as f32;
                                let dep = 0.12 + 0.30 * (k / 8.0) * tempera_glyph_depth;
                                let gx = ox + w * (0.12 + k * 0.095) + cam_x * 0.3;
                                let gh = h * (0.10 + 0.16 * (k / 8.0)) * (0.5 + 0.8 * tempera_glyph_depth);
                                window.paint_quad(fill(rect(gx, cy - gh * 0.5, 3.0 + 3.0 * (k / 8.0), gh), tint(0.05 * k, dep * 0.5)));
                            }
                        }
                    }
                }
                "tilt" => {
                    // Italic momentum: leaning ribbons of light.
                    let n_rib = ribbons.round() as i32;
                    for i in 0..n_rib {
                        let off = (i as f32 - (n_rib as f32 - 1.0) * 0.5) * (w * 0.085);
                        let lean_px = h * lean;
                        let x0 = cx + off - lean_px * 0.5;
                        let sway = (time * 0.6 + i as f32 * 0.7).sin() * 14.0;
                        let c = tint(0.06 * i as f32, (0.07 + 0.05 * beat) * intensity.min(1.4));
                        let pts = [
                            point(px(x0 + sway), px(oy)),
                            point(px(x0 + 16.0 + sway), px(oy)),
                            point(px(x0 + 16.0 + lean_px + sway), px(oy + h)),
                            point(px(x0 + lean_px + sway), px(oy + h)),
                        ];
                        paint_poly(window, &pts, c);
                    }
                }
                "partita" => {
                    // Staircase of translucent steps, each rail stepping up.
                    let n = stair_rows.round() as i32;
                    for i in 0..n {
                        let k = i as f32 / (n - 1) as f32;
                        let x0 = ox + w * 0.08 + k * w * 0.68;
                        let y0 = oy + h * (0.72 - k * 0.40);
                        let a = 0.10 + 0.08 * (time * 1.1 + k * 3.0).sin().abs() * beat;
                        window.paint_quad(fill(rect(x0, y0, w * 0.13, 2.0), tint(0.35 * k, a * 1.5)));
                        window.paint_quad(fill(rect(x0, y0 - 28.0, 1.5, 28.0), tint(0.35 * k, a * 1.2)));
                        paint_circle(window, x0 + 2.0, y0 - 28.0, 3.0, tint(0.35 * k, a * 2.4));
                    }
                }
                "fume" => {
                    // Slow smoke plumes curling upward.
                    let cam_t = if fume_cam_mode == 0 { (time * 6.0).floor() / 6.0 } else { time };
                    let cam_shift = (cam_t * 0.16 * fume_cam_speed).sin() * w * 0.05 * fume_cam_speed;
                    if !fume_geom {
                        // Geometric backdrop: receding line grid and frames.
                        for i in 0..7 {
                            let gy = oy + h * (0.16 + i as f32 * 0.115);
                            window.paint_quad(fill(rect(ox + w * 0.06 + cam_shift, gy, w * 0.88, 1.0), tint(0.05 * i as f32, 0.09 * fume_bg_op)));
                        }
                        for i in 0..9 {
                            let k = (i as f32 - 4.0) / 4.0;
                            let x0 = cx + k * w * 0.16 + cam_shift;
                            let x1 = cx + k * w * 0.44 + cam_shift;
                            let pts = [
                                point(px(x0), px(oy + h * 0.74)),
                                point(px(x0 + 1.6), px(oy + h * 0.74)),
                                point(px(x1 + 2.0), px(oy + h * 0.22)),
                                point(px(x1), px(oy + h * 0.22)),
                            ];
                            paint_poly(window, &pts, tint(0.0, 0.08 * fume_bg_op));
                        }
                    }
                    for i in 0..(plumes.round() as i32) {
                        let k = i as f32;
                        let base_x = ox + w * (0.08 + k * (0.84 / plumes.max(1.0)));
                        let rise = (cam_t * 0.22 * fume_cam_speed.max(0.05) + k * 0.17).rem_euclid(1.0);
                        let fy = oy + h * (0.94 - rise * 0.74);
                        let fx = base_x + cam_shift + (rise * 5.0 + k).sin() * 34.0 * rise;
                        soft_stage_blob(window, fx, fy, 26.0 + 22.0 * rise, tint(0.04 * k, 0.10 * (1.0 - rise) * beat * intensity.min(1.4) * fume_bg_op));
                    }
                    if !fume_print {
                        // Print registration marks in the corners.
                        let pm = 18.0;
                        let pa = 0.26 * fume_bg_op;
                        for (px_, py_) in [(ox + pm, oy + pm), (ox + w - pm, oy + pm), (ox + pm, oy + h - pm), (ox + w - pm, oy + h - pm)] {
                            window.paint_quad(fill(rect(px_ - 5.0, py_, 11.0, 1.2), tint(0.0, pa)));
                            window.paint_quad(fill(rect(px_, py_ - 5.0, 1.2, 11.0), tint(0.0, pa)));
                        }
                    }
                }
                "claddagh" => {
                    // Two interlocked rings with a small heart-like crown point.
                    let ccx = cx + w * cl_pos_x;
                    let ccy = cy + h * cl_pos_y;
                    let r = w.min(h) * 0.17 * cl_radius;
                    let ca = cl_tilt.cos();
                    let cb = cl_tilt.sin();
                    for i in 0..64 {
                        let a = i as f32 / 64.0 * std::f32::consts::TAU;
                        let c = tint(0.02, 0.38 * beat);
                        let ox0 = r * a.cos() - r * 0.55;
                        let oy0 = r * a.sin();
                        let ox1 = r * a.cos() + r * 0.55;
                        let oy1 = r * a.sin();
                        paint_circle(window, ccx + ox0 * ca - oy0 * cb, ccy + ox0 * cb + oy0 * ca, 1.7, c);
                        paint_circle(window, ccx + ox1 * ca - oy1 * cb, ccy + ox1 * cb + oy1 * ca, 1.7, Hsla { h: (c.h + 0.10).rem_euclid(1.0), ..c });
                    }
                    if cl_ring_trans {
                        // Inner "translation" ring: scaled bead circle for the
                        // secondary line language (native stand-in for ring text).
                        let ir = r * 0.62 * cl_trans_scale;
                        let n = 36;
                        for i in 0..n {
                            let a = i as f32 / n as f32 * std::f32::consts::TAU - time * 0.25;
                            let bead = 1.0 + 0.9 * (a * 3.0 + time).sin().abs();
                            let ox2 = ir * a.cos();
                            let oy2 = ir * a.sin();
                            paint_circle(window, ccx + ox2 * ca - oy2 * cb, ccy + ox2 * cb + oy2 * ca, bead, tint(0.12, 0.34 * beat));
                        }
                    }
                    if cl_axis {
                        window.paint_quad(fill(rect(ox + w * 0.10, ccy, w * 0.80, 1.0), tint(0.0, 0.14)));
                        window.paint_quad(fill(rect(ccx, oy + h * 0.12, 1.0, h * 0.76), tint(0.0, 0.10)));
                    }
                    let pulse = 1.0 + 0.16 * (time * 1.8).sin().abs() * beat;
                    soft_stage_blob(window, ccx, ccy - r * 1.55, r * 0.45 * pulse, tint(0.06, 0.34));
                }
                "monet" => {
                    // Painterly dabs: water-lily ellipses around a golden diagonal.
                    let tilt = -0.55;
                    let diag = (w + h) * 0.5;
                    let flip = |x: f32| if monet_mirror { ox + (ox + w) - x } else { x };
                    let d0 = flip(ox + w * 0.08);
                    let dir = if monet_mirror { -1.0 } else { 1.0 };
                    let pts = [
                        point(px(d0), px(oy + h)),
                        point(px(d0 + dir * diag * 0.5), px(oy)),
                        point(px(d0 + dir * diag * 0.5 + 18.0), px(oy)),
                        point(px(d0 + 18.0), px(oy + h)),
                    ];
                    paint_poly(window, &pts, tint(0.04, 0.08));
                    for i in 0..(dabs.round() as i32) {
                        let k = i as f32;
                        let raw_x = ox + w * ((k * 0.271 + 0.04 * (time * 0.18 + k).sin()).rem_euclid(1.0));
                        let dx = flip(raw_x);
                        let dy = oy + h * ((k * 0.413 + 0.12).fract());
                        soft_stage_blob(window, dx, dy, 24.0 + (i % 4) as f32 * 14.0, tint(0.06 * (i % 7) as f32, 0.14 * intensity.min(1.4) * beat));
                    }
                    // Painted portrait frame: square / circle / arch.
                    let pcx = cx + w * monet_portrait_x;
                    let pcy = oy + h * 0.34;
                    let pr = w.min(h) * 0.13;
                    let pc = if monet_portrait_source == 1 {
                        Hsla { h: (accent.h + 0.02).rem_euclid(1.0), s: 0.55, l: 0.56, a: 0.20 * intensity.min(1.4) }
                    } else {
                        tint(0.04, 0.16 * intensity.min(1.4))
                    };
                    match monet_portrait_style {
                        1 => {
                            paint_circle(window, pcx, pcy, pr, pc);
                            paint_circle(window, pcx, pcy, pr * (1.05 + 0.03 * beat), tint(0.08, 0.24));
                            paint_circle(window, pcx, pcy, pr * 0.92, Hsla { a: 0.0, ..pc });
                        }
                        2 => {
                            // Arch: rounded top + rectangular body.
                            paint_circle(window, pcx, pcy - pr * 0.2, pr * 0.82, pc);
                            window.paint_quad(fill(rect(pcx - pr * 0.82, pcy - pr * 0.2, pr * 1.64, pr * 1.0), pc));
                            for i in 0..18 {
                                let a = std::f32::consts::PI + i as f32 / 17.0 * std::f32::consts::PI;
                                paint_circle(window, pcx + pr * 0.86 * a.cos(), pcy - pr * 0.2 + pr * 0.86 * a.sin(), 1.5, tint(0.08, 0.28));
                            }
                        }
                        _ => {
                            window.paint_quad(fill(rect(pcx - pr, pcy - pr, pr * 2.0, pr * 2.0), pc));
                            for i in 0..4 {
                                let off = i as f32 * 3.0;
                                window.paint_quad(fill(rect(pcx - pr - off, pcy - pr - off, pr * 2.0 + off * 2.0, 1.4), tint(0.08, 0.26)));
                                window.paint_quad(fill(rect(pcx - pr - off, pcy + pr + off - 1.4, pr * 2.0 + off * 2.0, 1.4), tint(0.08, 0.26)));
                            }
                        }
                    }
                    if monet_show_av {
                        // Audio visualisation in Folia's three styles.
                        let avx = cx;
                        let avy = oy + h * 0.80;
                        match monet_audio_style {
                            1 => {
                                for i in 0..36 {
                                    let k = i as f32 / 35.0;
                                    let ax = ox + w * (0.18 + k * 0.64);
                                    let ay = avy + (k * 8.0 + time * 2.2).sin() * (6.0 + 14.0 * beat);
                                    paint_circle(window, ax, ay, 2.0 + 1.2 * beat, tint(0.10, 0.32 * intensity.min(1.4)));
                                }
                            }
                            2 => {
                                for i in 0..18 {
                                    let a = i as f32 / 18.0 * std::f32::consts::TAU + time * 0.5;
                                    let rr = 26.0 + 12.0 * beat * (0.6 + 0.4 * (a * 3.0).sin().abs());
                                    paint_circle(window, avx + rr * a.cos(), avy + rr * 0.42 * a.sin(), 2.2, tint(0.08 * i as f32, 0.30));
                                }
                            }
                            _ => {
                                for i in 0..28 {
                                    let k = i as f32;
                                    let bh = 4.0 + 20.0 * ((k * 0.6 + time * 2.4).sin().abs() * (0.5 + 0.5 * energy));
                                    let bx = ox + w * (0.26 + k * 0.017);
                                    window.paint_quad(fill(rect(bx, avy - bh * 0.5, 4.0, bh), tint(0.05 * (i % 6) as f32, 0.30 * intensity.min(1.4))));
                                }
                            }
                        }
                    }
                    let _ = tilt;
                }
                "pendolo" => {
                    // Clock-dial arc + swinging pendulum.
                    let pcx = cx + w * pend_wheel_x + (time * 0.35).sin() * 14.0 * pend_parallax;
                    let pcy = oy + h * pend_wheel_y + (time * 0.27).cos() * 9.0 * pend_parallax;
                    let r = w.min(h) * pend_arc_r * 0.72;
                    let cos_t = pend_tilt.cos();
                    let sin_t = pend_tilt.sin();
                    let rot = |dx: f32, dy: f32| -> (f32, f32) {
                        (dx * cos_t - dy * sin_t, dx * sin_t + dy * cos_t)
                    };
                    if pend_center_grad {
                        soft_stage_blob(window, pcx, pcy, r * 1.55, tint(0.04, 0.12 * beat));
                        let disc = (0..40).map(|i| {
                            let rr = r * 0.55 * (1.0 - i as f32 / 40.0 * 0.65);
                            (0..36).map(|k| {
                                let a = k as f32 / 36.0 * std::f32::consts::TAU;
                                let (dx, dy) = rot(rr * a.cos(), rr * a.sin());
                                (pcx + dx, pcy + dy)
                            }).collect::<Vec<_>>()
                        }).collect::<Vec<_>>();
                        for ring in disc {
                            paint_poly(window, &ring.iter().map(|(x, y)| point(px(*x), px(*y))).collect::<Vec<_>>(), tint(0.02, 0.045));
                        }
                    }
                    if pend_cover_face {
                        // Cover stand-in at the dial centre.
                        let face = (0..48).map(|k| {
                            let a = k as f32 / 48.0 * std::f32::consts::TAU;
                            let rr = r * 0.78 * (1.0 + 0.02 * (time * 1.6 + a).sin());
                            let (dx, dy) = rot(rr * a.cos(), rr * a.sin());
                            point(px(pcx + dx), px(pcy + dy))
                        }).collect::<Vec<_>>();
                        paint_poly(window, &face, tint(0.06, 0.20 + 0.05 * beat));
                        for k in 0..24 {
                            let a = k as f32 / 24.0 * std::f32::consts::TAU + time * 0.15;
                            let (dx, dy) = rot(r * 0.86 * a.cos(), r * 0.86 * a.sin());
                            paint_circle(window, pcx + dx, pcy + dy, 1.8, tint(0.05, 0.30));
                        }
                    }
                    let tick_r = 1.7 + 0.7 * ((pend_snappiness - 0.5) / 3.5).clamp(0.0, 1.0);
                    for i in 0..84 {
                        if i % 7 == 0 { continue; }
                        let a = -std::f32::consts::FRAC_PI_2 + (i as f32 / 84.0 - 0.5) * pend_arc_angle.to_radians();
                        let (dx, dy) = rot(r * a.cos(), r * a.sin());
                        paint_circle(window, pcx + dx, pcy + dy, tick_r, tint(0.0, if pend_line_glow { 0.44 } else { 0.26 }));
                    }
                    let raw_sw = (time * 1.15).sin();
                    let snap_pow = pend_snappiness.round().clamp(1.0, 6.0) as i32;
                    let swing = raw_sw.powi(snap_pow) * 0.62 * if pend_mirror { -1.0 } else { 1.0 };
                    let len = r * 1.05;
                    let (bdx, bdy) = rot(swing * len, len * 0.74 * swing.cos() + len * 0.12);
                    let bx = pcx + bdx;
                    let by = pcy + bdy;
                    for seg in 0..12 {
                        let k = seg as f32 / 11.0;
                        let (sdx, sdy) = rot(swing * len * k, (len * 0.74 * swing.cos() + len * 0.12) * k);
                        paint_circle(window, pcx + sdx, pcy + sdy, 1.2, tint(0.02, 0.24));
                    }
                    paint_circle(window, bx, by, (12.0 + 4.0 * beat) * (0.7 + 0.3 * pend_active_scale), tint(0.10, 0.46));
                    if pend_gear > 0 {
                        for gi in 0..(if pend_gear >= 2 { 12 } else { 6 }) {
                            let a = gi as f32 / 12.0 * std::f32::consts::TAU + time * 0.3;
                            let (dx, dy) = rot(r * 1.18 * a.cos(), r * 1.18 * a.sin());
                            paint_circle(window, pcx + dx, pcy + dy, 3.0, tint(0.04, 0.22));
                        }
                    }
                }
                "cappella" => {
                    // Chat chorus: stacked speech balloons with beat dots.
                    {
                        let ax = ox + w * 0.16;
                        let ay = oy + h * 0.16;
                        let ar = w.min(h) * 0.075;
                        match cap_avatar {
                            1 => {
                                paint_circle(window, ax, ay, ar, tint(0.04, 0.26 + 0.04 * beat));
                                paint_circle(window, ax - ar * 0.32, ay - ar * 0.12, ar * 0.12, white(0.55));
                                paint_circle(window, ax + ar * 0.32, ay - ar * 0.12, ar * 0.12, white(0.55));
                                for k in 0..7 {
                                    let a = 0.35 + k as f32 / 6.0 * 2.44;
                                    paint_circle(window, ax + ar * 0.45 * a.cos(), ay + ar * 0.18 + ar * 0.45 * a.sin(), 1.2, white(0.42));
                                }
                            }
                            2 => {
                                paint_circle(window, ax, ay, ar, tint(0.0, 0.42 * beat.max(0.5)));
                                paint_circle(window, ax, ay, ar * 0.74, tint(0.16, 0.30));
                            }
                            3 => {
                                for k in 0..24 {
                                    if k % 2 == 0 {
                                        let a0 = k as f32 / 24.0 * std::f32::consts::TAU;
                                        let a1 = (k as f32 + 0.7) / 24.0 * std::f32::consts::TAU;
                                        paint_circle(window, ax + ar * a0.cos(), ay + ar * a0.sin(), 1.8, tint(0.08, 0.34));
                                        paint_circle(window, ax + ar * a1.cos(), ay + ar * a1.sin(), 1.8, tint(0.08, 0.34));
                                    }
                                }
                                paint_circle(window, ax, ay, ar * 0.20, tint(0.12, 0.30));
                            }
                            _ => {
                                // Cover avatar: painted disc.
                                paint_circle(window, ax, ay, ar, tint(0.02, 0.30));
                                paint_circle(window, ax, ay, ar * 0.82, tint(0.10, 0.22));
                                paint_circle(window, ax, ay, ar * (1.08 + 0.04 * beat), tint(0.06, 0.16));
                            }
                        }
                    }
                    for i in 0..(bubbles_n.min(10) as i32) {
                        let k = i as f32;
                        let bw = w * (0.20 + (i % 3) as f32 * 0.04);
                        let bh = 30.0 + (i % 2) as f32 * 8.0;
                        let bx = if i % 2 == 0 { ox + w * 0.09 + (time * 0.12 * speed).sin() * 8.0 } else { ox + w * 0.71 - (time * 0.10 * speed).cos() * 8.0 };
                        let by = oy + h * (0.10 + k * 0.125);
                        let c = tint(0.05 * k, 0.14 + 0.05 * beat);
                        window.paint_quad(fill(rect(bx, by, bw, bh), c));
                        for d in 0..(if cappella_emo { 3 } else { 0 }) {
                            let a = 0.5 + 0.5 * (time * 4.0 + d as f32 + k).sin();
                            let ex = bx + 16.0 + d as f32 * 11.0;
                            let ey = by + bh * 0.5;
                            if cap_emoji_pack == 1 {
                                // Custom sticker pack: little rotated squares / stars.
                                let sz = 4.0 + 1.2 * a;
                                if d % 2 == 0 {
                                    window.paint_quad(fill(rect(ex - sz, ey - sz, sz * 2.0, sz * 2.0), Hsla { a: 0.45 + 0.4 * a, l: 0.9, s: 0.3, h: c.h }));
                                } else {
                                    for s in 0..4 {
                                        let ang = s as f32 * std::f32::consts::FRAC_PI_2 + time * 1.5;
                                        paint_circle(window, ex + sz * ang.cos(), ey + sz * ang.sin(), 1.9, Hsla { a: 0.5 + 0.35 * a, l: 0.92, s: 0.3, h: c.h });
                                    }
                                }
                            } else {
                                paint_circle(window, ex, ey, 2.4, Hsla { a: 0.45 + 0.4 * a, l: 0.9, s: 0.3, h: c.h });
                            }
                        }
                    }
                }
                "diorama" => {
                    // Tiny box theatre: proscenium arch + receding floor grid.
                    let mot = diorama_motion.max(0.05);
                    let cam_t = time * diorama_cam_speed.max(0.05) * mot;
                    let react = 1.0 + energy.clamp(0.0, 1.0) * 0.08 * diorama_audio;
                    let arch_r = w.min(h) * 0.34 * react;
                    let arch_a = 0.24 * (0.25 + 0.75 * diorama_geo);
                    for i in 0..70 {
                        let a = std::f32::consts::PI + i as f32 / 69.0 * std::f32::consts::PI;
                        let c = tint(0.02, arch_a + 0.08 * energy * diorama_audio);
                        window.paint_quad(fill(rect(cx + arch_r * a.cos() - 1.0, cy - 20.0 + arch_r * a.sin() * 0.7, 2.5, 2.5), c));
                    }
                    if diorama_scene_glow {
                        soft_stage_blob(window, cx, cy + h * 0.10, w.min(h) * (0.26 + 0.10 * diorama_geo * 0.5), tint(0.06, (0.10 + 0.08 * energy * diorama_audio) * beat));
                        soft_stage_blob(window, cx, oy + h * 0.72, w.min(h) * 0.20 * react, tint(0.10, 0.08 * beat));
                    }
                    let grid_rows = diorama_particles.max(4);
                    for i in 0..grid_rows {
                        let k = ((i as f32 + (cam_t * 0.35).rem_euclid(1.0) * 1.0) / grid_rows as f32).fract();
                        let fy = oy + h * (0.60 + k * k * 0.32 * diorama_geo.max(0.25));
                        let ga = 0.14 * diorama_geo * (0.55 + 0.45 * k);
                        window.paint_quad(fill(rect(ox + w * (0.16 - 0.10 * k), fy, w * (0.68 + 0.20 * k), 1.0), tint(0.0, ga)));
                    }
                    let persp = diorama_geo.max(0.2);
                    for i in 0..9 {
                        let a = (i as f32 - 4.0) * 0.16 * persp;
                        window.paint_quad(fill(rect(cx + a * w * 0.08, oy + h * 0.66, 1.0, h * 0.28 * persp), tint(0.0, 0.16 * persp)));
                    }
                    if diorama_show_p && diorama_geo > 0.02 {
                        let n = (diorama_particles as f32 * 1.6).round() as usize;
                        for i in 0..n {
                            let k = i as f32;
                            let fx = ox + w * ((k * 0.618 + 0.07 * (cam_t * 0.35 + k).sin()).rem_euclid(1.0));
                            let fy = oy + h * (0.16 + (k * 0.37 + cam_t * 0.05 * (0.5 + k / n as f32 * 0.5)).rem_euclid(0.72));
                            let r = (1.6 + (i % 3) as f32 * 0.9) * diorama_p_scale;
                            let pa = (0.25 + 0.35 * energy * diorama_audio) * diorama_geo;
                            if diorama_p_glow && diorama_p_glow_int > 0.01 {
                                paint_circle(window, fx, fy, r * (2.2 + 1.4 * diorama_p_glow_int.min(1.5)), tint(0.05 * (i % 5) as f32, pa * 0.22 * diorama_p_glow_int));
                                soft_stage_blob(window, fx, fy, r * (3.2 + 2.0 * diorama_p_glow_int.min(1.6)), tint(0.05 * (i % 5) as f32, pa * 0.35 * diorama_p_glow_int.min(1.4)));
                            }
                            paint_circle(window, fx, fy, r, tint(0.05 * (i % 6) as f32, pa));
                        }
                    }
                }
                "cadenza" => {
                    // Solo flourish: looping calligraphy quill trails.
                    if cadenza_beam > 0.01 {
                        for i in 0..4 {
                            let off = (i as f32 - 1.5) * w * 0.14;
                            let sway = (time * 0.22 * cadenza_motion.max(0.05) + i as f32).sin() * 18.0 * cadenza_motion;
                            let x0 = ox + w * 0.5 + off + sway;
                            let slant = h * 0.20;
                            let pts = [
                                point(px(x0), px(oy)),
                                point(px(x0 + 16.0), px(oy)),
                                point(px(x0 + 16.0 + slant), px(oy + h)),
                                point(px(x0 + slant), px(oy + h)),
                            ];
                            paint_poly(window, &pts, tint(0.05 * i as f32, 0.05 * cadenza_beam * intensity.min(1.4) * beat));
                        }
                    }
                    for i in 0..(flourishes.round() as i32) {
                        for seg in 0..70 {
                            let k = seg as f32 / 69.0;
                            let fx = ox + w * (0.10 + k * 0.80);
                            let fy = cy
                                + (k * std::f32::consts::TAU * (1.0 + i as f32 * 0.35) - time * 0.8 * cadenza_motion).sin()
                                    * (h * 0.12 + i as f32 * 16.0)
                                    * (0.25 + 0.75 * cadenza_motion)
                                + (i as f32 - 1.0) * 54.0;
                            paint_circle(window, fx, fy, 1.9, tint(0.06 * i as f32, 0.23 * beat));
                        }
                    }
                }
                "lumiere" => {
                    // Prism rays scattered from an off-centre lamp.
                    let lx = ox + w * 0.22;
                    let ly = oy + h * 0.20;
                    let lit = 0.55 + 0.45 * lumiere_unlit;
                    let resp = 1.0 + energy * 0.20 * lumiere_audio;
                    if lumiere_dark > 0.01 {
                        window.paint_quad(fill(rect(ox, oy, w, h), white(0.0)));
                        window.paint_quad(fill(rect(ox, oy, w, h * 0.16), Hsla { a: 0.22 * lumiere_dark, h: 0.0, s: 0.0, l: 0.02 }));
                        window.paint_quad(fill(rect(ox, oy + h * 0.84, w, h * 0.16), Hsla { a: 0.22 * lumiere_dark, h: 0.0, s: 0.0, l: 0.02 }));
                    }
                    soft_stage_blob(window, lx, ly, w.min(h) * (0.22 + 0.06 * lumiere_bloom) * resp, tint(0.0, 0.30 * beat * lumiere_light * lit));
                    let n_rays = (9.0 + lumiere_motes * 5.0 + lumiere_fog * 3.0) as i32;
                    for i in 0..n_rays {
                        let sweep = (1.0 - 0.6 * lumiere_dark);
                        let a = 0.28 + i as f32 * 0.16 + (time * 0.12).sin() * 0.05 * sweep;
                        let len = w * 0.9 * resp;
                        let sp = 0.045 * (1.0 - 0.4 * lumiere_dark);
                        let pts = [
                            point(px(lx), px(ly)),
                            point(px(lx + len * a.cos()), px(ly + len * a.sin())),
                            point(px(lx + len * (a + sp).cos()), px(ly + len * (a + sp).sin())),
                        ];
                        paint_poly(window, &pts, tint(0.09 * i as f32, 0.07 * intensity.min(1.4) * lumiere_light * lit * (0.55 + 0.45 * resp)));
                        if lumiere_trails {
                            // Fading after-images lagging the ray sweep.
                            for t in 1..4 {
                                let ta = a - t as f32 * 0.035;
                                let tl = len * (0.72 - 0.12 * t as f32);
                                let tp = [
                                    point(px(lx), px(ly)),
                                    point(px(lx + tl * ta.cos()), px(ly + tl * ta.sin())),
                                    point(px(lx + tl * (ta + sp * 0.7).cos()), px(ly + tl * (ta + sp * 0.7).sin())),
                                ];
                                paint_poly(window, &tp, tint(0.09 * i as f32, 0.030 * intensity.min(1.4) * lumiere_light * lit / t as f32));
                            }
                        }
                    }
                    if lumiere_line_art {
                        // Fine engraved arcs around the lamp.
                        for ring in 0..3 {
                            let rr = w.min(h) * (0.10 + ring as f32 * 0.075) * resp;
                            for k in 0..48 {
                                if k % 3 == 0 { continue; }
                                let a = k as f32 / 48.0 * std::f32::consts::TAU + time * 0.05 * (ring as f32 + 1.0);
                                paint_circle(window, lx + rr * a.cos(), ly + rr * a.sin(), 1.1, tint(0.04 * ring as f32, 0.20 * lit));
                            }
                        }
                    }
                    if lumiere_front {
                        // Large out-of-focus foreground bokeh.
                        for i in 0..6 {
                            let k = i as f32;
                            let bx = ox + w * ((k * 0.317 + 0.05 * (time * 0.09 + k).sin()).rem_euclid(1.0));
                            let by = oy + h * ((k * 0.53 + 0.11 * (time * 0.07 + k).cos()).rem_euclid(1.0));
                            soft_stage_blob(window, bx, by, w.min(h) * (0.10 + 0.05 * (i % 3) as f32), tint(0.10 * k, 0.07 * lumiere_bloom * lit));
                        }
                    }
                    if lumiere_frame {
                        let m = 22.0;
                        let fa = 0.16 * lit;
                        window.paint_quad(fill(rect(ox + m, oy + m, w - 2.0 * m, 1.2), tint(0.0, fa)));
                        window.paint_quad(fill(rect(ox + m, oy + h - m, w - 2.0 * m, 1.2), tint(0.0, fa)));
                        window.paint_quad(fill(rect(ox + m, oy + m, 1.2, h - 2.0 * m), tint(0.0, fa)));
                        window.paint_quad(fill(rect(ox + w - m, oy + m, 1.2, h - 2.0 * m), tint(0.0, fa)));
                    }
                }
                "hanabi" => {
                    // Fireworks: several complete bursts + drifting embers.
                    for b in 0..hanabi_bursts {
                        let bx = ox + w * (0.20 + b as f32 * 0.19);
                        let by = oy + h * (0.22 + (b % 2) as f32 * 0.24);
                        let age = (time * 0.42 + b as f32 * 0.27).rem_euclid(1.0);
                        let rad = w.min(h) * (0.04 + age * 0.23);
                        if hanabi_rings && age < 0.75 {
                            let ring_a = (1.0 - age / 0.75) * 0.30 * beat;
                            for k in 0..44 {
                                let a = k as f32 / 44.0 * std::f32::consts::TAU + b as f32 * 0.4;
                                paint_circle(window, bx + rad * 0.92 * a.cos(), by + rad * 0.92 * a.sin(), 1.4, tint(0.08 * b as f32, ring_a));
                            }
                        }
                        for i in 0..hanabi_sparks {
                            let a = i as f32 / hanabi_sparks as f32 * std::f32::consts::TAU + b as f32 * 0.7;
                            let hue = match hanabi_color {
                                1 => 0.02,
                                2 => 0.0,
                                3 => (b as f32 * 0.17).rem_euclid(1.0),
                                _ => 0.08 * b as f32 + 0.03 * (i % 5) as f32,
                            };
                            let twinkle = if hanabi_sparkle > 0.01 { 1.0 - hanabi_sparkle * 0.6 * ((time * 9.0 + i as f32 * 2.3).sin().abs()) } else { 1.0 };
                            let c = tint(hue, (0.62 * (1.0 - age) * beat * twinkle).clamp(0.0, 1.0));
                            let fx = bx + rad * a.cos() * (0.85 + 0.15 * age);
                            let fy = by + rad * a.sin() + age * age * h * 0.07 * hanabi_gravity;
                            paint_circle(window, fx, fy, (2.4 + 1.2 * (1.0 - age)) * (0.7 + 0.3 * hanabi_sparkle.max(0.2)), c);
                            if hanabi_trail > 0.01 {
                                let tr = 8.0 + 26.0 * hanabi_trail;
                                let dx = a.cos() * tr;
                                let dy = a.sin() * tr + age * h * 0.05 * hanabi_gravity;
                                for (t, f) in [(0.25f32, 0.45f32), (0.55, 0.26), (0.85, 0.12)] {
                                    paint_circle(window, fx - dx * t * hanabi_trail, fy - dy * t * hanabi_trail, 1.6 + (1.0 - age) * 0.8, Hsla { a: c.a * f * hanabi_trail, ..c });
                                }
                            }
                        }
                    }
                }
                "machi" => {
                    // Neon street: glowing sign slabs + bokeh window blocks.
                    let cam_pan = machi_azimuth.sin() * w * 0.16;
                    let cam_comp = machi_azimuth.cos().abs().max(0.35);
                    let cam_lift = machi_elevation.sin() * h * 0.14;
                    let floor_y = oy + h * 0.74 + cam_lift;
                    let cam_x = |x: f32| cx + (x - cx) * machi_zoom * cam_comp + cam_pan;
                    for i in 0..machi_signs {
                        let k = i as f32;
                        let raw_x = ox + w * (0.06 + k * (0.88 / machi_signs.max(2) as f32));
                        let bx = cam_x(raw_x);
                        let bw = w * 0.075 * machi_zoom * cam_comp;
                        let bh = h * (0.18 + (i % 3) as f32 * 0.08) * machi_zoom;
                        let by = floor_y - bh;
                        let flick = 0.55 + 0.45 * (time * (2.0 + k * 0.4) + k * 2.1).sin().abs();
                        let ne = (0.14 + 0.10 * beat) * (0.35 + 0.65 * machi_neon) * (1.0 - machi_flicker + machi_flicker * flick);
                        let c = tint(0.1 * k, ne);
                        window.paint_quad(fill(rect(bx, by, bw, bh), c));
                        for row in 0..3 {
                            let wy = by + 14.0 + row as f32 * (bh * 0.22);
                            window.paint_quad(fill(rect(bx + 8.0, wy, (bw - 16.0).max(4.0), 5.0), tint(0.10 * k + 0.05, c.a * 2.2)));
                        }
                    }
                    if machi_reflect {
                        window.paint_quad(fill(rect(ox, floor_y + 2.0, w, h * 0.16), tint(0.05, 0.16 * machi_neon)));
                    }
                    if machi_rain > 0.01 {
                        for i in 0..((42.0 * machi_rain) as i32) {
                            let k = i as f32;
                            let rx = ox + ((k * 79.0) % 101.0) / 100.0 * w;
                            let ry = oy + (time * (220.0 + (i % 5) as f32 * 30.0) + k * 57.0).rem_euclid(h);
                            window.paint_quad(fill(rect(rx, ry, 1.2, 16.0), tint(0.55, 0.14)));
                        }
                    }
                }
                "metaphor" => {
                    // Geometric metaphors: orbiting triangles and dashed arrow.
                    let grav_drop = meta_gravity * 16.0;
                    for i in 0..meta_count {
                        let r = w.min(h) * (0.15 + i as f32 * 0.10);
                        let a0 = time * (0.25 + i as f32 * 0.12) * meta_orbit.max(0.01) + i as f32 * 2.0;
                        let pts: Vec<Point<Pixels>> = (0..3)
                            .map(|v| {
                                let a = a0 + v as f32 * std::f32::consts::TAU / 3.0;
                                point(px(cx + r * a.cos()), px(cy + r * a.sin() + grav_drop * (i as f32 + 1.0) * 0.35))
                            })
                            .collect();
                        let c = tint(0.08 * i as f32, 0.20);
                        if meta_fill > 0.01 {
                            paint_poly(window, &pts, Hsla { a: (0.12 + 0.22 * meta_fill).min(0.8), ..c });
                        }
                        // Outline stroke whose weight honours `line_width`.
                        let steps = 14;
                        for seg in 0..3 {
                            let p0 = pts[seg];
                            let p1 = pts[(seg + 1) % 3];
                            for s in 0..steps {
                                let k = s as f32 / (steps - 1) as f32;
                                let x = f32::from(p0.x) + (f32::from(p1.x) - f32::from(p0.x)) * k;
                                let y = f32::from(p0.y) + (f32::from(p1.y) - f32::from(p0.y)) * k;
                                paint_circle(window, x, y, (meta_width * 0.42).clamp(0.5, 2.6), tint(0.08 * i as f32, 0.22));
                            }
                        }
                    }
                    if !meta_minimal {
                        for i in 0..14 {
                            let k = (i as f32 / 14.0 + time * 0.05 * meta_arrow).rem_euclid(1.0);
                            let fx = ox + w * (0.14 + k * 0.72);
                            let fy = oy + h * 0.78 + (k * 5.0 + time * 0.5).sin() * 8.0 + (k - 0.5).abs() * grav_drop;
                            paint_circle(window, fx, fy, 2.2, tint(0.02, 0.28));
                        }
                    }
                }
                "nebbia" => {
                    // Fog & rain: drifting mist bands plus slanted drops.
                    if neb_doodles > 0.01 {
                        let dn = (2.0 + neb_doodles * 7.0) as i32;
                        for i in 0..dn {
                            let k = i as f32;
                            let dcx = ox + w * ((k * 0.317 + 0.08).rem_euclid(0.86) + 0.07);
                            let dcy = oy + h * ((k * 0.53 + 0.11).rem_euclid(0.76) + 0.12);
                            let dr = 12.0 * neb_doodle_size * (0.7 + 0.5 * neb_doodles);
                            let col = tint(0.06 * k, 0.22 * neb_doodles * intensity.min(1.3));
                            let wob = (time * 0.8 + k * 1.7).sin() * 0.12;
                            match i % 3 {
                                0 => {
                                    // Spiral scribble.
                                    for s in 0..18 {
                                        let a = s as f32 * 0.5 + wob + time * 0.15;
                                        let rr = dr * s as f32 / 18.0;
                                        paint_circle(window, dcx + rr * a.cos(), dcy + rr * a.sin(), 1.5, col);
                                    }
                                }
                                1 => {
                                    // Zigzag squiggle.
                                    for s in 0..12 {
                                        let u = s as f32 / 11.0;
                                        paint_circle(window, dcx - dr + u * dr * 2.0, dcy + (u * 9.0 + wob).sin() * dr * 0.45, 1.5, col);
                                    }
                                }
                                _ => {
                                    // Little star / cross doodle.
                                    for s in 0..4 {
                                        let a = s as f32 * std::f32::consts::FRAC_PI_4 + 0.2;
                                        for u in 0..4 {
                                            let kk = (u as f32 - 1.5) / 3.0;
                                            paint_circle(window, dcx + dr * kk * a.cos(), dcy + dr * kk * a.sin(), 1.4, col);
                                        }
                                    }
                                }
                            }
                        }
                    }
                    for i in 0..((6.0 * neb_fog) as i32) {
                        let fx = ox + w * ((i as f32 * 0.23 + time * 0.06).rem_euclid(1.0));
                        let fy = oy + h * (0.18 + i as f32 * 0.13) + (time * 0.4 + i as f32).sin() * 12.0;
                        soft_stage_blob(window, fx, fy, w.min(h) * 0.28, tint(0.03, 0.08 * intensity.min(1.4)));
                    }
                    for i in 0..((42.0 * neb_rain) as i32) {
                        let k = i as f32;
                        let rx = ox + ((k * 79.0) % 101.0) / 100.0 * w + (time * 40.0 * neb_wind).rem_euclid(w);
                        let ry = oy + (time * (130.0 + (i % 5) as f32 * 22.0) + k * 57.0).rem_euclid(h);
                        let col = if neb_color_mono { Hsla { s: 0.0, ..tint(0.0, 0.16) } } else { tint(0.02, 0.16) };
                        window.paint_quad(fill(rect(rx, ry, 1.3, (14.0 + (i % 4) as f32 * 5.0) * neb_drop), col));
                    }
                }
                _ => {
                    // "classic" (Luminous) + default: soft breathing halos,
                    // sweeping diagonal light beams and rising light motes.
                    soft_stage_blob(window, cx, cy, w.min(h) * (0.34 + 0.03 * beat), tint(0.0, 0.14 * intensity.min(1.5) * beat));
                    soft_stage_blob(window, cx - w * 0.24, cy - h * 0.12, w.min(h) * 0.18, tint(-0.10, 0.12 * beat));
                    soft_stage_blob(window, cx + w * 0.25, cy + h * 0.10, w.min(h) * 0.20, tint(0.10, 0.10 * beat));
                    for i in 0..5 {
                        let off = (i as f32 - 2.0) * w * 0.115 + (time * 0.32).sin() * 34.0 + word_spacing * 0.0 + motion_amount * 0.0 + float_amp * 0.0;
                        let pts = [
                            point(px(cx + off), px(oy + h * 0.08)),
                            point(px(cx + off + 22.0), px(oy + h * 0.08)),
                            point(px(cx + off + 22.0 + h * 0.24), px(oy + h * 0.92)),
                            point(px(cx + off + h * 0.24), px(oy + h * 0.92)),
                        ];
                        paint_poly(window, &pts, tint(0.04 * i as f32, 0.05 * intensity.min(1.5)));
                    }
                    for i in 0..24 {
                        let k = i as f32;
                        let rise = (time * (0.16 * (0.5 + motion_amount * 0.5)) + k * 0.137).rem_euclid(1.0);
                        let mx = ox + w * ((k * 0.383 + 0.06 * (time * 0.2 + k).sin()).rem_euclid(1.0));
                        let my = oy + h * (0.88 - rise * 0.76);
                        paint_circle(window, mx, my, 1.8 + (i % 3) as f32 * 0.8, tint(0.05 * (i % 8) as f32, 0.32 * (1.0 - rise)));
                    }
                }
            }
        },
    )
    .absolute()
    .left_0()
    .top_0()
    .size_full()
    .opacity(decor_opacity * if show_neighbors { 1.0 } else { 0.85 });

    // Word-level Folia tunables (spacing / breathing float / rotation /
    // handwriting approximation / transition / sizing / neighbour lines).
    let avoid_overlap = p("avoid_overlap") > 0.5;
    let word_spacing = if id == "classic" {
        p("word_spacing").clamp(0.0, 2.0)
    } else if id == "claddagh" {
        (p("letter_spacing").clamp(-4.0, 14.0) / 14.0).max(0.0)
    } else {
        0.3
    };
    let float_amp = if id == "classic" {
        p("float_amp").clamp(0.0, 2.0)
    } else {
        1.0
    };
    let word_rotation = if id == "classic" {
        p("word_rotation") > 0.5
    } else {
        true
    };
    let handwriting = p("handwriting") > 0.5;
    let blend_idx = p("blend_mode").round() as i32;
    let size_mult = match blend_idx { 1 => 0.9, 2 => 1.16, _ => 1.0 };
    let style_size = match id {
        "cadenza" => cadenza_font_scale,
        "fume" => fume_hero_scale,
        _ => 1.0,
    };
    let lyric_width = (width * width_ratio * size_mult * style_size * (1.0 + (scale - 1.0) * 1.35)).clamp(300.0, width * 2.4);
    let show_translation = if id == "monet" {
        p("show_description") > 0.5
            && match p("description_mode").round() as i32 {
                1 => true,
                2 => false,
                _ => p("show_translation") > 0.5,
            }
    } else {
        p("show_translation") > 0.5
    };
    let base_transition = if p("style_transition") > 0.5 { 0.45 + 0.25 * motion_amount } else { 0.08 };
    let style_transition = if id == "fume" {
        base_transition * (0.35 + 1.3 * p("text_hold_ratio").clamp(0.2, 1.0))
    } else if id == "sonnet" && !sonnet_transitions {
        0.04
    } else {
        base_transition
    };
    let tune = StageTune {
        spacing: word_spacing * if avoid_overlap { 1.35 } else { 1.0 },
        float_amp,
        handwriting,
        word_rotation,
        transition: style_transition,
        show_translation,
        show_next: show_neighbors && !(id == "lumiere" && !lumiere_window),
        legacy_layout: id == "classic" && p("legacy_layout") > 0.5,
        word_motion: match id {
            "sonnet" => p("typography_motion").clamp(0.0, 2.0),
            "tempera" => p("glyph_motion").clamp(0.0, 2.0),
            _ => 1.0,
        },
        whole_line: id == "tempera" && p("whole_line") > 0.5,
        text_invert: id == "tempera" && p("text_inversion") > 0.5,
        keyword_colors: (id == "tune" && p("keyword_colors") > 0.5)
            || (id == "monet" && p("keyword_coloring") > 0.5),
        guide_lines: if id == "partita" { p("guide_lines") > 0.5 } else { true },
        semantic_layout: if id == "partita" { p("semantic_layout") > 0.5 } else { true },
        stagger_min: if id == "partita" { p("stagger_min").clamp(0.0, 400.0) } else { 20.0 },
        stagger_max: if id == "partita" { p("stagger_max").clamp(0.0, 600.0) } else { 100.0 },
        row_limit: if id == "partita" { p("rows").round().clamp(0.0, 16.0) as usize } else { 0 },
        stretch: if id == "tempera" { tempera_stretch } else { 0.5 },
        split_prob: if id == "tilt" { p("split_prob").clamp(0.0, 1.0) } else { 0.75 },
        tilt_prob: if id == "tilt" { p("tilt_prob").clamp(0.0, 1.0) } else { 0.35 },
        color_scheme: if id == "tilt" { p("color_scheme").round() as i32 } else { 0 },
        focus_scale: if id == "claddagh" { p("focus_scale").clamp(0.4, 1.4) } else { 1.0 },
        text_bloom: if id == "lumiere" { p("text_bloom").clamp(0.0, 2.0) } else { 1.0 },
    };
    let mut words = stage_words(
        snapshot,
        lang,
        lyric_width,
        match id {
            "tune" | "tempera" | "partita" | "diorama" | "metronome" => StageStyle::Steps,
            "sonnet" | "tilt" | "claddagh" | "pendolo" => StageStyle::Tilt,
            _ => StageStyle::Flow,
        },
        false,
        accent,
        motion,
        tune,
    );
    // Optional glow: layered translucent copy behind the main words.
    if f.heavy_stage_glow {
        words = words.opacity(1.0);
    }
    let mut area = v_flex().relative().flex_1().min_h_0().w_full();
    if bg_dim > 0.01 {
        area = area.child(div().absolute().left_0().top_0().size_full().bg(rgba(0x00000000 | ((bg_dim * 255.0) as u32).min(240) << 24)));
    }
    area = area.child(ornament).child(words.opacity(text_opacity));
    // Small style caption + dimension tag, akin to Folia's stage label.
    // Kept in the normal flow below the lyrics foot so it never covers the
    // translation or the next-line preview.
    area = area.child(
        h_flex()
            .w_full()
            .flex_shrink_0()
            .justify_center()
            .pb(px(10.))
            .child(
                div()
                    .px(px(10.))
                    .py(px(3.))
                    .rounded_full()
                    .when(f.heavy_stage_glass, |d| d.bg(rgba(0xFFFFFF14)).border(px(1.)).border_color(rgba(0xFFFFFF24)))
                    .when(!f.heavy_stage_glass, |d| d.bg(rgba(0x00000066)))
                    .opacity(f.heavy_stage_ui_opacity.clamp(0.2, 1.0))
                    .text_size(px(10.5))
                    .text_color(white(0.62))
                    .font_family(font_family)
                    .child(format!(
                        "{} · {:.1}× · {:.1}×",
                        id,
                        scale,
                        speed
                    )),
            ),
    );
    let _ = zh;
    area
}
/// Theme colours derived from the actual cover thumbnail when its cache is
/// warm, falling back to the stable per-cover hash palette otherwise.
pub(crate) fn cover_theme(image: Option<&str>) -> (Hsla, Hsla, Hsla) {
    let Some(url) = image.filter(|u| !u.is_empty()) else {
        return crate::home::daily_palette(None);
    };
    let Some([r, g, b]) = crate::artwork::dominant_color(url, 600) else {
        return crate::home::daily_palette(Some(url));
    };
    palette_from_rgb(r, g, b)
}

pub(crate) fn palette_from_rgb(r: u8, g: u8, b: u8) -> (Hsla, Hsla, Hsla) {
    let (rf, gf, bf) = (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
    let max = rf.max(gf).max(bf);
    let min = rf.min(gf).min(bf);
    let l = (max + min) / 2.0;
    let d = max - min;
    let s = if d.abs() < 1e-4 { 0.0 } else { d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-4) };
    let hue = if d.abs() < 1e-4 {
        0.0
    } else if (max - rf).abs() < 1e-4 {
        60.0 * ((gf - bf) / d).rem_euclid(6.0)
    } else if (max - gf).abs() < 1e-4 {
        60.0 * ((bf - rf) / d + 2.0)
    } else {
        60.0 * ((rf - gf) / d + 4.0)
    };
    let sat = s.clamp(0.28, 0.86);
    let mk = |dl: f32, ds: f32| Hsla {
        // gpui-fast hue is 0..1.
        h: hue.rem_euclid(360.0) / 360.0,
        s: (sat + ds).clamp(0.12, 1.0),
        l: dl.clamp(0.02, 0.95),
        a: 1.0,
    };
    (mk(0.13, 0.0), mk(0.34, -0.04), mk(0.62, 0.06))
}

fn paint_poly(window: &mut Window, pts: &[Point<Pixels>], color: Hsla) {
    let mut path = PathBuilder::fill();
    path.add_polygon(pts, true);
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

fn paint_circle(window: &mut Window, cx: f32, cy: f32, r: f32, color: Hsla) {
    if r <= 0.5 {
        return;
    }
    let mut pts: Vec<Point<Pixels>> = Vec::with_capacity(20);
    for i in 0..20 {
        let a = std::f32::consts::TAU * i as f32 / 20.0;
        pts.push(point(px(cx + r * a.cos()), px(cy + r * a.sin())));
    }
    paint_poly(window, &pts, color);
}

fn paint_soft_blob(
    window: &mut Window,
    cx: f32,
    cy: f32,
    radius: f32,
    hue: f32,
    sat: f32,
    alpha: f32,
) {
    for ring in 0..12 {
        let k = 1.0 - ring as f32 / 12.0;
        let col = Hsla {
            h: hue.rem_euclid(360.0) / 360.0,
            s: sat,
            l: 0.52,
            a: alpha * (0.45 + 0.55 * k),
        };
        paint_circle(window, cx, cy, radius * k, col);
    }
}

/// Folia-aligned native backdrops. Five local built-ins are reproduced with
/// the same character as the Folia project's WebGL implementations, using
/// only `paint_quad`/`paint_path` so every GPU works without a shader.
/// `ambient` is the whole-window overlay on non-player pages (mostly light
/// tint + particles so UI stays readable); on the player it paints the full
/// opaque backdrop.
fn paint_folia_backdrop(
    window: &mut Window,
    ox: f32,
    oy: f32,
    w: f32,
    h: f32,
    frame: &StageFrame,
    style: &str,
    base_hue: f32,
    palette: (Hsla, Hsla, Hsla),
    ambient: bool,
    params: &std::collections::BTreeMap<String, f32>,
) {
    let (deep, rich, glow) = palette;
    let bgmode = format!("bg:{style}");
    let bp = |key: &str| hv_get(params, &bgmode, key);
    let bspeed = bp("speed").clamp(0.0, 2.5);
    let btime = frame.time * bspeed;
    let time0 = frame.time;
    let time = if bspeed <= 0.001 { time0 } else { btime };
    let energy = (frame.energy.clamp(0.0, 1.0) * if bp("energy_gain") > 0.0 { bp("energy_gain").clamp(0.0, 2.0) } else { 1.0 }).clamp(0.0, 2.0);
    let short = w.min(h).max(1.0);
    let rect = |window: &mut Window, x0: f32, y0: f32, x1: f32, y1: f32, col: Hsla| {
        if x1 > x0 + 0.2 && y1 > y0 + 0.2 {
            window.paint_quad(fill(
                Bounds::new(point(px(x0), px(y0)), size(px(x1 - x0), px(y1 - y0))),
                col,
            ));
        }
    };
    let base = |h: f32, s: f32, l: f32, a: f32| Hsla { h: h.rem_euclid(360.0) / 360.0, s, l, a };
    let seed = (deep.h * 0.13 + 1.0).max(0.1);
    if ambient {
        // Whole-window ambient pass over normal pages: translucent wash only.
        let wash = Hsla {
            a: 0.12,
            ..deep
        };
        window.paint_quad(fill(
            Bounds::new(point(px(ox), px(oy)), size(px(w), px(h))),
            Hsla { a: 0.12, ..wash },
        ));
    } else {
        // Opaque base gradient shared by all built-ins, tinted by the cover.
        let bands = 30;
        let bh = h / bands as f32 + 1.0;
        for i in 0..bands {
            let t = i as f32 / (bands - 1) as f32;
            let col = Hsla {
                h: (deep.h * 360.0 + frame.hue * 0.12 + 8.0 * t).rem_euclid(360.0) / 360.0,
                s: deep.s.clamp(0.2, 0.82),
                l: (0.035 + deep.l * 0.45 * (1.0 - t) + 0.018 * energy).clamp(0.02, 0.32),
                a: 0.98,
            };
            rect(window, ox, oy + t * (h - bh), ox + w, oy + t * (h - bh) + bh, col);
        }
    }
    let bg_overlay = bp("overlay").clamp(0.0, 0.85);
    if bg_overlay > 0.005 && !ambient {
        rect(window, ox, oy, ox + w, oy + h, Hsla { h: 0.0, s: 0.0, l: 0.0, a: bg_overlay * if style == "latent" || style == "nomand" { 0.6 } else { 1.0 } });
    }
    let k_alpha = if ambient { 0.24 } else { 1.0 };
    match style {
        "common" => {
            // Cover-hue fluid field with floating geometric shapes.
            let blob_n = bp("blobs").round().clamp(1.0, 10.0) as i32;
            let geo_op = bp("geo_opacity").clamp(0.0, 1.0);
            for i in 0..blob_n {
                let fx = (0.5 + 0.38 * (time * 0.11 + i as f32 * 1.4).sin()) * w;
                let fy = (0.5 + 0.34 * (time * 0.09 + i as f32 * 2.1).cos()) * h;
                let hue = rich.h + i as f32 * 22.0 + frame.hue * 0.2;
                paint_soft_blob(
                    window,
                    ox + fx,
                    oy + fy,
                    short * (0.30 + 0.08 * (i as f32 * 1.7 + seed).sin()),
                    hue,
                    0.72,
                    (0.030 + 0.020 * energy) * k_alpha,
                );
            }
            // Geometric outlines: tilted triangles and diamond frames.
            for i in 0..6 {
                if geo_op <= 0.01 { break; }
                let cx = (0.1 + 0.8 * ((i as f32 * 0.37 + seed * 0.13) % 1.0)) * w;
                let cy = (0.12 + 0.76 * ((i as f32 * 0.61 + 0.17) % 1.0)) * h;
                let r = short * (0.045 + 0.022 * ((i * 3) as f32).sin());
                let rot = time * (0.16 + i as f32 * 0.03) * (if i % 2 == 0 { 1.0 } else { -1.0 }) + i as f32 * 0.9;
                let mut pts = Vec::with_capacity(3);
                for k in 0..3 {
                    let a = rot + std::f32::consts::TAU * k as f32 / 3.0;
                    pts.push(point(px(ox + cx + r * a.cos()), px(oy + cy + r * a.sin())));
                }
                // stroke as thin filled ribbon
                for seg in 0..3 {
                    let p0 = pts[seg];
                    let p1 = pts[(seg + 1) % 3];
                    let mx = (p0.x + p1.x) * 0.5;
                    let my = (p0.y + p1.y) * 0.5;
                    let col = Hsla {
                        h: (glow.h * 360.0 + i as f32 * 26.0 + frame.hue * 0.2).rem_euclid(360.0) / 360.0,
                        s: 0.7,
                        l: 0.74,
                        a: (0.34 + 0.2 * energy) * k_alpha * geo_op,
                    };
                    paint_circle(window, f32::from(mx), f32::from(my), 1.5, col);
                    paint_circle(window, f32::from(p0.x), f32::from(p0.y), 1.5, col);
                }
            }
        }
        "monet" => {
            // Painterly diagonal split: soft gradient one side, dabs of
            // impressionist colour on the other.
            let monet_soft = bp("blur").clamp(0.0, 2.0);
            let monet_dabs = bp("dabs").clamp(0.25, 2.0);
            let monet_drift = bp("drift_enabled") > 0.5;
            let monet_drift_rate = bp("drift").clamp(0.0, 2.5);
            let monet_gray = bp("grayscale") > 0.5;
            let n = (90.0 * monet_dabs).round().clamp(12.0, 200.0) as usize;
            for i in 0..n {
                let fx = ((i as f32 * 0.618 + seed * 0.17) % 1.0) * w;
                let fy = ((i as f32 * 0.381 + 0.23) % 1.0) * h;
                if fx + fy * 0.6 < w * 0.52 {
                    continue;
                }
                let wob = if monet_drift && monet_drift_rate > 0.001 {
                    (time * 0.22 * monet_drift_rate + i as f32 * 1.3).sin()
                } else {
                    0.0
                };
                let rw = w * (0.032 + 0.028 * (i as f32 * 2.7).sin().abs());
                let rh = h * (0.012 + 0.018 * ((i * 7) as f32).sin().abs());
                let hue = match i % 4 {
                    0 => rich.h * 360.0 + 14.0,
                    1 => glow.h * 360.0 + 24.0,
                    2 => deep.h * 360.0 + 180.0,
                    _ => base_hue + 38.0,
                };
                let col = Hsla {
                    h: (hue + wob * 5.0).rem_euclid(360.0) / 360.0,
                    s: if monet_gray { 0.0 } else { (0.62 - 0.15 * monet_soft).clamp(0.1, 0.9) },
                    l: 0.48 + 0.18 * wob,
                    a: ((0.20 + 0.13 * energy) * k_alpha * (0.55 + 0.45 * monet_soft)).min(0.8),
                };
                let x = ox + fx + wob * w * 0.008;
                let y = oy + fy;
                // Slightly rotated oval via polygon.
                let mut pts = Vec::with_capacity(12);
                for k in 0..12 {
                    let a = std::f32::consts::TAU * k as f32 / 12.0;
                    let ca = a.cos();
                    let sa = a.sin();
                    let tilt = 0.35f32;
                    let ex = rw * ca;
                    let ey = rh * sa;
                    let px_ = x + ex * tilt.cos() - ey * tilt.sin();
                    let py_ = y + ex * tilt.sin() + ey * tilt.cos();
                    pts.push(point(px(px_), px(py_)));
                }
                paint_poly(window, &pts, col);
            }
            // Soft blurred blooms along the diagonal.
            if bp("streaks") > 0.5 {
                for i in 0..3 {
                    let fx = (0.55 + i as f32 * 0.16) * w;
                    let fy = (0.35 + 0.22 * (i as f32 * 1.9 + time * 0.1).sin()) * h;
                    paint_soft_blob(window, ox + fx, oy + fy, short * (0.30 + 0.06 * monet_soft), glow.h * 360.0 + i as f32 * 34.0, if monet_gray { 0.0 } else { 0.58 }, 0.022 * k_alpha);
                }
            }
        }
        "nomand" => {
            // Dithered mosaic field: quantized palette cells shimmering in waves.
            let eff = bp("effect").round().clamp(0.0, 5.0) as i32;
            let cell_size = bp("size").clamp(0.5, 12.0);
            let steps = bp("color_steps").round().clamp(1.0, 7.0);
            let inverted = bp("inverted") > 0.5;
            let orig_col = bp("original_colors") > 0.5;
            let ht_r = bp("halftone_radius").clamp(0.1, 2.0);
            let mat = bp("dithering_type").round().clamp(0.0, 2.0) as i32;
            let cols = ((46.0 * 3.0 / cell_size).round()).clamp(14.0, 96.0) as usize;
            let rows = (cols as f32 * h / w).round().clamp(10.0, 96.0) as usize;
            let cw = w / cols as f32;
            let ch = h / rows as f32;
            for j in 0..rows {
                for i in 0..cols {
                    let u = i as f32 / cols as f32;
                    let v = j as f32 / rows as f32;
                    let wave = (u * 9.0 + time * 0.8 + (v * 6.0 + seed).sin() * 1.4).sin();
                    let cell_check = match mat { 0 => (i + j) % 2, 1 => (i / 2 + j / 2) % 2, _ => (i + j) % 4 };
                    let pick = (((wave * 0.5 + 0.5) * steps).floor() as usize + cell_check) % 5;
                    let (hue, mut light) = match pick % 5 {
                        0 => (deep.h * 360.0, 0.12),
                        1 => (rich.h * 360.0, 0.28 + 0.1 * energy),
                        2 => (glow.h * 360.0, 0.52),
                        3 => (base_hue + 40.0, 0.42),
                        _ => (deep.h * 360.0 + 180.0, 0.22),
                    };
                    if inverted { light = 1.0 - light; }
                    let a = if (i + j) % 3 == 0 { 0.70 } else { 0.36 };
                    let col = Hsla {
                        h: if orig_col { (u * 0.6 + 0.05).fract() } else { hue.rem_euclid(360.0) / 360.0 },
                        s: if orig_col { 0.42 } else { 0.58 },
                        l: (light + 0.04 * wave).clamp(0.05, 0.9),
                        a: a * if ambient { 0.26 } else { 0.8 },
                    };
                    let x = ox + i as f32 * cw;
                    let y = oy + j as f32 * ch;
                    if eff == 3 {
                        // Halftone: grid of dots whose radius follows brightness.
                        paint_circle(window, x + cw * 0.5, y + ch * 0.5, cw.min(ch) * 0.42 * (0.35 + 0.65 * light) * ht_r, Hsla { a: (col.a * 0.9).min(0.8), ..col });
                    } else if eff == 5 {
                        // ASCII: short vertical glyph-like bars in cells.
                        rect(window, x + cw * 0.30, y + ch * 0.22, x + cw * 0.70, y + ch * 0.78, col);
                        if pick % 2 == 0 {
                            rect(window, x + cw * 0.42, y + ch * 0.38, x + cw * 0.58, y + ch * 0.62, Hsla { a: 0.55, l: 0.08, s: 0.0, h: 0.0 });
                        }
                    } else if eff == 1 {
                        // Fluted glass: narrow vertical reeded strips.
                        let strip = (i % 4) as f32 * cw * 0.25;
                        rect(window, x + strip, y + 0.5, x + strip + cw * 0.25, y + ch - 0.5, col);
                    } else {
                        rect(window, x + 0.5, y + 0.5, x + cw - 0.5, y + ch - 0.5, col);
                        if pick % 4 == 2 {
                            paint_circle(window, x + cw * 0.5, y + ch * 0.5, cw.min(ch) * 0.18 * ht_r, Hsla { a: 0.42, ..glow });
                        }
                    }
                }
            }
            if eff == 1 {
                // Reeded glass highlight ridges.
                for i in 0..(cols / 4).max(4) {
                    let rx = ox + (i as f32 + 0.35) * cw * 4.0;
                    rect(window, rx, oy, rx + cw * 0.5, oy + h, Hsla { h: 0.0, s: 0.0, l: 1.0, a: 0.07 });
                }
            } else if eff == 2 {
                // Paper grain: scattered fine fibres over the palette field.
                for i in 0..180 {
                    let fx = ((i as f32 * 0.618 + seed) % 1.0) * w;
                    let fy = ((i as f32 * 0.381 + 0.17) % 1.0) * h;
                    rect(window, fx, fy, fx + 2.6, fy + 1.0, Hsla { h: 38.0 / 360.0, s: 0.25, l: 0.72, a: 0.10 });
                }
            } else if eff == 4 {
                // Lens distortion: concentric warm/cool refraction rings.
                for ring in 0..5 {
                    let rr = short * (0.12 + ring as f32 * 0.10);
                    for k in 0..72 {
                        let a = k as f32 / 72.0 * std::f32::consts::TAU + time * 0.15 * (if ring % 2 == 0 { 1.0 } else { -1.0 });
                        paint_circle(window, ox + w * 0.5 + rr * a.cos(), oy + h * 0.5 + rr * a.sin(), 2.0, Hsla { h: if ring % 2 == 0 { 0.55 } else { 0.95 }, s: 0.6, l: 0.75, a: 0.12 });
                    }
                }
            }
            if !ambient {
                // soft vignette bands top/bottom
                for band in 0..8 {
                    let t = band as f32 / 7.0;
                    rect(window, ox, oy + t * h * 0.16, ox + w, oy + (t + 1.0) * h * 0.16, Hsla { a: 0.045 * (1.0 - t), ..deep });
                    rect(window, ox, oy + h - (t + 1.0) * h * 0.16, ox + w, oy + h - t * h * 0.16, Hsla { a: 0.045 * (1.0 - t), ..deep });
                }
            }
        }
        "sora" => {
            if bp("blank") > 0.5 {
                return;
            }
            // Starfield nebula: soft nebula clouds + drifting twinkling stars.
            let star_bright = bp("brightness").clamp(0.2, 2.0);
            let stars = bp("stars").round().clamp(20.0, 400.0) as usize;
            for i in 0..4 {
                let fx = (0.25 + 0.22 * i as f32 + 0.05 * (time * 0.08 + i as f32).sin()) * w;
                let fy = (0.36 + 0.16 * (i as f32 * 1.7 + time * 0.07).cos()) * h;
                paint_soft_blob(
                    window,
                    ox + fx,
                    oy + fy,
                    short * (0.36 + 0.08 * i as f32),
                    if i % 2 == 0 { rich.h * 360.0 + 20.0 } else { base_hue + 190.0 },
                    0.66,
                    (0.018 + 0.008 * energy) * k_alpha,
                );
            }
            for i in 0..stars {
                let sx = ((i as f32 * 0.754877 + seed * 0.13) % 1.0) * w;
                let sy = ((i as f32 * 0.569840 + 0.07) % 1.0) * h;
                let twinkle = 0.45 + 0.55 * (time * (0.8 + (i % 7) as f32 * 0.13) + i as f32 * 2.3).sin().abs();
                let drift_x = (time * 2.0 * (0.3 + (i % 5) as f32 * 0.12)).sin() * 5.0;
                let drift_y = (time * 1.3 + i as f32).sin() * 3.0;
                let r = 0.7 + (i % 4) as f32 * 0.35;
                let col = Hsla {
                    h: (if i % 5 == 0 { glow.h * 360.0 + 30.0 } else { 45.0 + (i % 4) as f32 * 20.0 }) / 360.0,
                    s: 0.42,
                    l: 0.88,
                    a: ((0.35 + 0.6 * twinkle) * if ambient { 0.55 } else { 0.95 } * star_bright).clamp(0.0, 1.0),
                };
                paint_circle(window, ox + sx + drift_x, oy + sy + drift_y, r, col);
                if i % 17 == 0 {
                    // a few larger stars with a soft cross glow
                    paint_circle(window, ox + sx + drift_x, oy + sy + drift_y, r * 3.0, Hsla { a: col.a * 0.18, ..col });
                }
            }
        }
        _ => {
            // "latent" (default Folia backdrop): deep fluid mesh + halftone dot
            // matrix + flowing ribbons, breathing with the beat.
            let lat_mode = bp("display_mode").round().clamp(0.0, 2.0) as i32; // 0 dither, 1 mesh, 2 both
            let lat_swirl = bp("swirl").clamp(0.0, 1.0);
            let lat_distort = bp("distortion").clamp(0.0, 2.0);
            let lat_dot_op = bp("dot_opacity").clamp(0.0, 1.0);
            let lat_beat = if bp("enhanced_beat") > 0.5 { energy } else { energy * 0.4 };
            let cols = 34usize;
            let rows = (cols as f32 * h / w).round().clamp(14.0, 40.0) as usize;
            if lat_mode != 1 {
            for j in 0..rows {
                for i in 0..cols {
                    let u = i as f32 / cols as f32;
                    let v = j as f32 / rows as f32;
                    let n = (u * 7.0 + time * 0.55 * bp("dithering_speed").max(0.05) + (v * 5.0 + seed).sin() * 1.5).sin()
                        + (v * 8.0 - time * 0.4 * bp("dithering_speed").max(0.05) + (u * 4.0 + seed * 0.7).cos() * 1.2).sin();
                    let val = ((n * 0.25 + 0.5) * (0.55 + 0.45 * lat_beat)).clamp(0.05, 1.0);
                    let r = (short / rows as f32) * (0.10 + 0.24 * val);
                    let col = Hsla {
                        h: (if (i + j) % 5 == 0 { glow.h * 360.0 + 26.0 } else { rich.h * 360.0 + 10.0 }) / 360.0,
                        s: 0.62,
                        l: 0.58 + 0.2 * val,
                        a: ((0.16 + 0.34 * val) * k_alpha * lat_dot_op).clamp(0.0, 0.8),
                    };
                    let sw = lat_swirl * 0.10 * (u - 0.5) * (v - 0.5) * 4.0;
                    paint_circle(
                        window,
                        ox + ((u + 0.5 / cols as f32 + sw).rem_euclid(1.0)) * w,
                        oy + ((v + 0.5 / rows as f32 - sw).rem_euclid(1.0)) * h,
                        r,
                        col,
                    );
                }
            }
            }
            // Fluid mesh ribbons.
            if lat_mode != 0 {
            for band in 0..3 {
                let phase = band as f32 * 2.1 + seed * 0.3;
                let mut prev: Option<(f32, f32)> = None;
                for step in 0..=42 {
                    let u = step as f32 / 42.0;
                    let base_y = 0.25 + band as f32 * 0.24
                        + 0.12 * lat_distort * (u * std::f32::consts::TAU * 1.3 + time * (0.42 + band as f32 * 0.13) * bp("mesh_speed").max(0.05) + phase).sin()
                        + 0.05 * lat_distort * (u * std::f32::consts::TAU * 2.6 - time * 0.3 * bp("mesh_speed").max(0.05) + phase).sin();
                    let y = oy + base_y.clamp(0.04, 0.96) * h;
                    let x = ox + u * w;
                    if let Some((px0, py0)) = prev {
                        // connect with a short ribbon segment (rotated by stacking dots)
                        let dx = x - px0;
                        let dy = y - py0;
                        let steps = ((dx.abs() / 6.0).ceil() as usize).clamp(1, 8);
                        for s in 0..steps {
                            let t = (s as f32 + 0.5) / steps as f32;
                            let col = Hsla {
                                h: (rich.h * 360.0 + band as f32 * 36.0 + frame.hue * 0.18 + u * 30.0).rem_euclid(360.0) / 360.0,
                                s: 0.78,
                                l: 0.64,
                                a: (0.20 + 0.14 * energy) * k_alpha,
                            };
                            paint_circle(window, px0 + dx * t, py0 + dy * t, if ambient { 1.2 } else { 1.8 }, col);
                        }
                    }
                    prev = Some((x, y));
                }
            }
            }
            for i in 0..4 {
                let fx = (0.5 + 0.38 * (time * 0.08 + i as f32 * 1.6).sin()) * w;
                let fy = (0.5 + 0.34 * (time * 0.07 + i as f32 * 2.3).cos()) * h;
                paint_soft_blob(
                    window,
                    ox + fx,
                    oy + fy,
                    short * (0.30 + 0.06 * i as f32),
                    if i % 2 == 0 { rich.h * 360.0 + 8.0 } else { base_hue + 200.0 },
                    0.72,
                    (0.026 + 0.018 * energy) * k_alpha,
                );
            }
        }
    }
}

/// Full-window heavy stage backdrop. Used by AppView on every page (ambient
/// wash) and by Now Playing as its actual full-window background (opaque).
pub(crate) fn heavy_global_backdrop(
    frame: StageFrame,
    style: &str,
    base_hue: f32,
    palette: (Hsla, Hsla, Hsla),
    ambient: bool,
    params: &std::collections::BTreeMap<String, f32>,
) -> AnyElement {
    let style = style.to_string();
    let params = params.clone();
    canvas(
        |_, _, _| {},
        move |area, _, window, _| {
            let w = f32::from(area.size.width);
            let h = f32::from(area.size.height);
            if w <= 2.0 || h <= 2.0 {
                return;
            }
            let ox = f32::from(area.origin.x);
            let oy = f32::from(area.origin.y);
            paint_folia_backdrop(window, ox, oy, w, h, &frame, &style, base_hue, palette, ambient, &params);
        },
    )
    .absolute()
    .top(px(0.))
    .left(px(0.))
    .size_full()
    .into_any_element()
}

fn heavy_layer_canvas(frame: StageFrame, base_hue: f32, layer: StageLayers) -> AnyElement {
    canvas(
        |_, _, _| {},
        move |area, _, window, _| {
            let w = f32::from(area.size.width);
            let h = f32::from(area.size.height);
            if w <= 2.0 || h <= 2.0 {
                return;
            }
            let ox = f32::from(area.origin.x);
            let oy = f32::from(area.origin.y);
            let short = w.min(h);
            if layer == StageLayers::BACKGROUND {
                // Base: a dark vertical gradient tinted by the accent, drawn
                // as thin solid bands (no shader, so it works on every GPU).
                let base_h = (base_hue + frame.hue * 0.12).rem_euclid(360.0);
                let bands = 26;
                let bh = h / bands as f32 + 0.7;
                for i in 0..bands {
                    let t = i as f32 / (bands - 1) as f32;
                    let light = 0.022
                        + 0.036 * (1.0 - t)
                        + 0.026 * frame.energy * (0.35 + 0.65 * (1.0 - t));
                    let col = Hsla {
                        h: base_h / 360.0,
                        s: 0.58,
                        l: light,
                        a: 0.97,
                    };
                    let bounds = Bounds::new(
                        point(px(ox), px(oy + t * (h - bh))),
                        size(px(w), px(bh)),
                    );
                    window.paint_quad(fill(bounds, col));
                }
                // Orbs: each soft glow is stacked translucent circles, outer
                // first, so the core reads as a blurred bloom.
                for orb in frame.orbs.iter() {
                    let cx = ox + orb.x * w;
                    let cy = oy + orb.y * h;
                    let radius = orb.radius * short;
                    let hue = (base_hue + orb.hue_offset + frame.hue * 0.22).rem_euclid(360.0);
                    for ring in 0..14 {
                        let k = 1.0 - ring as f32 / 15.0;
                        let r = radius * k;
                        let alpha = 0.026
                            * (0.55 + 0.45 * frame.energy)
                            * (0.55 + 0.45 * k);
                        let col = Hsla {
                            h: hue / 360.0,
                            s: 0.80,
                            l: 0.55,
                            a: alpha,
                        };
                        let mut pts: Vec<Point<Pixels>> = Vec::with_capacity(24);
                        for step in 0..24 {
                            let angle = std::f32::consts::TAU * step as f32 / 24.0;
                            pts.push(point(px(cx + r * angle.cos()), px(cy + r * angle.sin())));
                        }
                        let mut path = PathBuilder::fill();
                        path.add_polygon(&pts, true);
                        if let Ok(path) = path.build() {
                            window.paint_path(path, col);
                        }
                    }
                }
            } else if layer == StageLayers::ORNAMENT {
                // Drifting sparks: tiny bright quads in related hues.
                for p in frame.particles.iter() {
                    let x = ox + p.x * w;
                    let y = oy + p.y * h;
                    let s = p.size;
                    let hue = (base_hue + p.hue_offset + frame.hue * 0.18).rem_euclid(360.0);
                    let col = Hsla {
                        h: hue / 360.0,
                        s: 0.82,
                        l: 0.78,
                        a: (p.alpha * 0.9).clamp(0.0, 1.0),
                    };
                    let bounds = Bounds::new(point(px(x - s * 0.5), px(y - s * 0.5)), size(px(s), px(s)));
                    window.paint_quad(fill(bounds, col));
                }
                // Beat pulse rings behind the lyric: decorative only, driven
                // by the decorative lyric energy (never by real audio data).
                if frame.energy > 0.015 {
                    let cx = ox + w * 0.5;
                    let cy = oy + h * 0.52;
                    for (scale, alpha) in [(1.0f32, 0.20f32), (1.38, 0.10)] {
                        let radius = short * (0.10 + 0.095 * frame.energy) * scale;
                        let col = Hsla {
                            h: (base_hue + frame.hue * 0.25).rem_euclid(360.0) / 360.0,
                            s: 0.75,
                            l: 0.72,
                            a: alpha * (0.35 + 0.65 * frame.energy),
                        };
                        let mut path = PathBuilder::stroke(px(1.3));
                        for step in 0..=40 {
                            let angle = std::f32::consts::TAU * step as f32 / 40.0;
                            let pt = point(px(cx + radius * angle.cos()), px(cy + radius * angle.sin()));
                            if step == 0 {
                                path.move_to(pt);
                            } else {
                                path.line_to(pt);
                            }
                        }
                        path.close();
                        if let Ok(path) = path.build() {
                            window.paint_path(path, col);
                        }
                    }
                }
            }
        },
    )
    .absolute()
    .top(px(0.))
    .left(px(0.))
    .size_full()
    .into_any_element()
}

/// A song's hot comment in a quiet part, as `quietCard` in `ui_quiet.go`
/// draws it: what it says, who said it and how liked it was; a click shows
/// the pane of comments.
fn quiet_card(
    comment: &jiyin_core::Comment,
    lang: Language,
    text_size: f32,
    max_width: f32,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let avatar = match comment
        .avatar_url
        .as_deref()
        .filter(|url| !url.is_empty())
    {
        Some(url) => crate::lazy::art(
            format!("quiet-{}", comment.id),
            url,
            96,
            crate::lazy::ArtSize::Square(22.),
            |src| img(src).size_full().rounded_full().into_any_element(),
        ),
        None => div()
            .size(px(22.))
            .flex_shrink_0()
            .rounded_full()
            .bg(white(0.14))
            .flex()
            .items_center()
            .justify_center()
            .child(
                Icon::new(IconName::User)
                    .size(px(11.))
                    .text_color(white(0.55)),
            )
            .into_any_element(),
    };
    let line_height = (text_size * 1.45).round();
    v_flex()
        .id("quiet-comment")
        .w_full()
        .max_w(px(max_width))
        .p(px(14.))
        .gap(px(12.))
        .rounded(px(16.))
        .cursor_pointer()
        .hover(|card| card.bg(white(0.06)))
        .on_click(cx.listener(|view, _, _, cx| {
            view.now_pane = NowPane::Comments;
            cx.notify();
        }))
        .child(
            h_flex()
                .gap(px(7.))
                .items_center()
                .child(
                    Icon::new(IconName::MessageCircle)
                        .size(px(14.))
                        .text_color(white(0.5)),
                )
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_bold()
                        .text_color(white(0.5))
                        .child(i18n::tr(lang, "Top Comment")),
                ),
        )
        .child(
            div()
                .w_full()
                .text_size(px(text_size))
                .font_semibold()
                .line_height(px(line_height))
                .text_color(white(0.95))
                .child(comment.text.clone()),
        )
        .child(
            h_flex()
                .gap(px(8.))
                .items_center()
                .child(avatar)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(13.))
                        .text_color(white(0.62))
                        .child(comment.author.clone()),
                )
                .when(comment.likes > 0, |row| {
                    row.child(
                        h_flex()
                            .gap(px(4.))
                            .items_center()
                            .child(
                                Icon::new(IconName::ThumbsUp)
                                    .size(px(13.))
                                    .text_color(white(0.45)),
                            )
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .text_color(white(0.48))
                                    .child(i18n::count_short(lang, comment.likes)),
                            ),
                    )
                }),
        )

        .into_any_element()
}

/// The line sung, or the dots through a break, with the translation and the
/// line coming next along the foot.
/// Shared word-level tunables resolved from `heavy_stage_params` for the
/// heavy stage. The plain stage uses `StageTune::default()`.
#[derive(Clone, Copy)]
struct StageTune {
    spacing: f32,
    float_amp: f32,
    handwriting: bool,
    word_rotation: bool,
    transition: f32,
    show_translation: bool,
    show_next: bool,
    // Cross-layout tunables resolved from the Folia catalogue. Flow, Steps
    // and Tilt each honour as many of them as their composition allows.
    legacy_layout: bool,
    /// Typography / glyph motion multiplier (Sonnet, Tempera).
    word_motion: f32,
    /// Tempera: show the whole row at once instead of word-by-word.
    whole_line: bool,
    /// Tempera: draw lyrics in a dark ink colour with a bright glow.
    text_invert: bool,
    /// Tune / Monet: tint keywords with the accent instead of plain white.
    keyword_colors: bool,
    /// Partita: draw the row guides.
    guide_lines: bool,
    /// Partita: phrase-aware units; false falls back to per-word units.
    semantic_layout: bool,
    stagger_min: f32,
    stagger_max: f32,
    /// Partita: cap on stair rows (0 = automatic by height).
    row_limit: usize,
    /// Tempera: glyph settle stretch amount.
    stretch: f32,
    /// Tilt: probability / leaning-part controls from the Folia panel.
    split_prob: f32,
    tilt_prob: f32,
    color_scheme: i32,
    /// Claddagh: leaning part scale relative to the focused text.
    focus_scale: f32,
    /// Lumiere: text glow multiplier.
    text_bloom: f32,
}

impl Default for StageTune {
    fn default() -> Self {
        Self {
            spacing: 0.0,
            float_amp: 1.0,
            handwriting: false,
            word_rotation: true,
            transition: 0.4,
            show_translation: true,
            show_next: true,
            legacy_layout: false,
            word_motion: 1.0,
            whole_line: false,
            text_invert: false,
            keyword_colors: false,
            guide_lines: true,
            semantic_layout: true,
            stagger_min: 20.0,
            stagger_max: 100.0,
            row_limit: 0,
            stretch: 0.5,
            split_prob: 0.75,
            tilt_prob: 0.35,
            color_scheme: 0,
            focus_scale: 1.0,
            text_bloom: 1.0,
        }
    }
}

fn stage_words(
    snapshot: &Snapshot,
    lang: Language,
    width: f32,
    style: StageStyle,
    sparks: bool,
    accent: Hsla,
    motion: bool,
    tune: StageTune,
) -> Div {
    let area = v_flex().flex_1().min_h_0().w_full();
    // While the lyrics are on their way, blocks stand in for the words.
    if snapshot.track.is_some() && !snapshot.lyrics_loaded {
        let font = (width * 0.045).clamp(36., 64.);
        return area
            .items_center()
            .justify_center()
            .child(crate::skeleton::stage_skeleton(font, width, motion));
    }
    let lines = snapshot.lyrics.as_ref().filter(|lines| !lines.is_empty());
    let Some(lines) = lines else {
        let loaded = snapshot.lyrics_loaded;
        return area.items_center().justify_center().child(
            div()
                .text_size(px(if loaded { 28. } else { 18. }))
                .when(!crate::fonts::stage().family.is_empty(), |d| {
                    d.font_family(crate::fonts::stage().family)
                })
                .font_weight(crate::fonts::stage().font_weight())
                .text_color(white(0.4))
                .child(if loaded {
                    i18n::tr(lang, "No lyrics. Enjoy the music.")
                } else {
                    i18n::tr(lang, "Lyrics will show here.")
                }),
        );
    };
    let position = snapshot.position;
    let current = usize::try_from(jiyin_lyrics::index(lines, position)).ok();
    let size = (width * 0.045).clamp(36., 64.);
    let breaking = match current {
        None => true,
        Some(index) => {
            index + 1 < lines.len()
                && position > lines[index].end + Duration::from_secs(1)
                && lines[index + 1].at.saturating_sub(lines[index].end)
                    > Duration::from_secs(4)
        }
    };
    let mut stage_box = v_flex().relative().flex_1().min_h_0().w_full();
    if let Some(index) = current {
        // The line before goes as the new one comes, over the first 0.4s of
        // the line, as `prevShown` in `ui_stage.go` keeps it.
        if motion && index > 0 {
            let since = position
                .saturating_sub(lines[index].at)
                .as_secs_f32();
            let trans = tune.transition.clamp(0.05, 2.5);
            if since < trans {
                let fade = 1.0 - ease_out_cubic(since / trans);
                stage_box = stage_box.child(stage_layer(
                    &lines[index - 1],
                    style,
                    size,
                    position,
                    fade,
                    sparks,
                    accent,
                    true,
                    motion,
                    tune,
                ));
            }
        }
    }
    let main: AnyElement = if breaking {
        let (from, to) = match current {
            None => (Duration::ZERO, lines[0].at),
            Some(index) => (lines[index].end, lines[index + 1].at),
        };
        interlude(position, from, to).into_any_element()
    } else {
        stage_layer(
            &lines[current.unwrap()],
            style,
            size,
            position,
            1.0,
            sparks,
            accent,
            false,
            motion,
            tune,
        )
        .into_any_element()
    };
    stage_box = stage_box.child(main);
    let main = stage_box.into_any_element();
    let mut foot: Vec<AnyElement> = Vec::new();
    if let Some(index) = current {
        let line = &lines[index];
        if tune.show_translation && !line.translation.is_empty() {
            foot.push(
                div()
                    .truncate()
                    .text_size(px(18.))
                    .font_semibold()
                    .text_color(white(0.72))
                    .child(line.translation.clone())
                    .into_any_element(),
            );
        }
        if tune.show_next {
            if let Some(next) = lines.get(index + 1) {
            foot.push(
                div()
                    .truncate()
                    .text_size(px(14.))
                    .text_color(white(0.32))
                    .child(next.text.clone())
                    .into_any_element(),
            );
        }
            }
    }
    area.child(main).when(!foot.is_empty(), |area| {
        area.child(
            v_flex()
                .w_full()
                .flex_shrink_0()
                .items_center()
                .gap(px(8.))
                .pb(px(24.))
                .children(foot),
        )
    })
}

/// The stage's style button: the name of the style showing, and the menu of
/// the others, as `stageStyleButton` in `ui_stage_styles.go` draws it.
fn stage_style_button(view: &AppView, cx: &mut Context<AppView>) -> AnyElement {
    let lang = view.lang;
    let active = view.settings.stage_style;
    let sparks = view.settings.stage_sparks;
    let current = i18n::tr(lang, active.name());
    let label = i18n::tr(lang, "Stage Style");
    let entity = cx.entity().downgrade();
    let menu = move |mut menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
        for style in StageStyle::ALL {
            let handle = entity.clone();
            menu = menu.item(
                PopupMenuItem::new(i18n::tr(lang, style.name()))
                    .checked(style == active)
                    .on_click(move |_, _, cx| {
                        let _ = handle.update(cx, |view, cx| {
                            if view.settings.stage_style != style {
                                view.settings.stage_style = style;
                                view.settings.save();
                                cx.notify();
                            }
                        });
                    }),
            );
        }
        // Whether the words throw sparks as they are sung, as the menu in
        // `stageStyleButton` in `ui_stage_styles.go` offers.
        let handle = entity.clone();
        menu = menu.separator().item(
            PopupMenuItem::new(i18n::tr(lang, "Sparks"))
                .checked(sparks)
                .on_click(move |_, _, cx| {
                    let _ = handle.update(cx, |view, cx| {
                        view.settings.stage_sparks = !view.settings.stage_sparks;
                        view.settings.save();
                        cx.notify();
                    });
                }),
        );
        menu
    };
    Button::new("stage-style")
        .custom(
            ButtonCustomVariant::new(cx)
                .foreground(white(0.55))
                .hover(white(0.06))
                .active(white(0.06)),
        )
        .rounded_full()
        .label(current)
        .icon(Icon::new(IconName::ChevronDown).size(px(12.)))
        .tooltip(label)
        .accessibility_label(label)
        .dropdown_menu_with_anchor(Anchor::TopRight, menu)

        .into_any_element()
}

/// One-click switch between the native light stage and the mounted Folia
/// heavy stage. Shown in the Stage tab row in both states.
fn stage_mode_button(view: &AppView, cx: &mut Context<AppView>) -> AnyElement {
    let zh = view.lang == Language::Chinese;
    let available = crate::style_pack::stage_available();
    let heavy = view.settings.floating.heavy_stage && available;
    let label = if heavy {
        if zh { "轻型舞台" } else { "Light Stage" }
    } else {
        if zh { "重型舞台" } else { "Heavy Stage" }
    };
    let tip = if heavy {
        if zh { "当前：重型 Folia 舞台 · 点击切换到轻型并卸载重型" } else { "Heavy Folia stage · click to switch to light and unmount heavy" }
    } else if available {
        if zh { "点击切换到 Folia 重型舞台" } else { "Switch to the heavy Folia stage" }
    } else {
        if zh { "请先在设置 → 舞台中下载并启用 Folia 舞台组件" } else { "Download and enable the Folia stage component in Settings → Stage first" }
    };
    Button::new("stage-mode-toggle")
        .custom(
            ButtonCustomVariant::new(cx)
                .foreground(if heavy { white(0.92) } else { white(0.62) })
                .hover(white(0.10))
                .active(white(0.12)),
        )
        .rounded_full()
        .label(label)
        .tooltip(tip)
        .accessibility_label(tip)
        .on_click(cx.listener(|view, _, _, cx| {
            if view.settings.floating.heavy_stage {
                view.settings.floating.heavy_stage = false;
                view.pending_heavy_stage = false;
                view.settings.save();
                view.np_reveal = 1.0;
                view.np_move_at = Instant::now();
                view.np_reveal_gen += 1;
                cx.notify();
            } else if crate::style_pack::stage_available() {
                view.settings.floating.heavy_stage = true;
                view.pending_heavy_stage = false;
                view.settings.save();
                view.np_reveal = 1.0;
                view.np_move_at = Instant::now();
                view.np_reveal_gen += 1;
                cx.notify();
            } else {
                let msg = if view.lang == Language::Chinese {
                    "请先在设置 → 舞台中下载并启用 Folia 舞台组件"
                } else {
                    "Download and enable the Folia stage component in Settings → Stage first"
                };
                view.toast(msg, cx);
            }
        }))
        .into_any_element()
}

/// Stage-page quality menu: render resolution, antialias and frame-rate cap
/// applied live to the mounted Folia WebView2 (the same values stay editable
/// numerically in Settings -> Stage -> Performance).
fn heavy_quality_button(view: &AppView, cx: &mut Context<AppView>) -> AnyElement {
    let zh = view.lang == Language::Chinese;
    let open = view.heavy_menu_open == Some(4);
    let btn = Button::new("heavy-quality")
        .custom(ButtonCustomVariant::new(cx).foreground(if open { white(0.96) } else { white(0.62) }).hover(white(0.08)).active(white(0.08)))
        .rounded_full()
        .label(if zh { "画质" } else { "Quality" })
        .icon(Icon::new(IconName::ChevronDown).size(px(12.)))
        .tooltip(if zh { "重型舞台 · 分辨率 / 抗锯齿 / 帧率" } else { "Heavy stage · resolution / antialias / frame rate" })
        .accessibility_label(if zh { "重型舞台 · 画质" } else { "Heavy stage quality" })
        .on_click(cx.listener(move |view, _, _, cx| heavy_toggle_menu(view, 4, cx)))
        .into_any_element();
    heavy_menu_host(view, 4, btn, cx)
}
fn heavy_lyric_style_button(view: &AppView, cx: &mut Context<AppView>) -> AnyElement {
    let lang = view.lang;
    let zh = lang == Language::Chinese;
    let active = view.settings.floating.heavy_stage_lyrics_style.clone();
    let mut current = match active.as_str() {
        "classic" => "经典 · 流光", "sonnet" => "商籁", "tune" => "律动", "still" => "静帧", "tempera" => "蛋彩", "tilt" => "倾斜", "partita" => "云阶", "fume" => "烟雾", "claddagh" => "克拉达", "monet" => "莫奈", "pendolo" => "钟摆", "cappella" => "卡佩拉", "diorama" => "镜台", "cadenza" => "华彩", "lumiere" => "绘光", "hanabi" => "花火", "machi" => "町景", "metaphor" => "隐喻", "nebbia" => "雾笺", _ => "经典 · 流光"
    }.to_string();
    if active.starts_with("mod:") {
        if let Some(m) = crate::folia_mods::style_modes().into_iter().find(|m| m.mode_id == active) {
            current = if zh { m.label_zh } else { m.label_en };
        }
    }
    let current = if zh { current } else {
        match active.as_str() { "classic" => "Classic · Luminous".to_string(), "sonnet" => "Sonnet".into(), "tune" => "Tune".into(), "still" => "Still".into(), "tempera" => "Tempera".into(), "tilt" => "Tilt".into(), "partita" => "Partita".into(), "fume" => "Fume".into(), "claddagh" => "Claddagh".into(), "monet" => "Monet".into(), "pendolo" => "Pendolo".into(), "cappella" => "Cappella".into(), "diorama" => "Diorama".into(), "cadenza" => "Cadenza".into(), "lumiere" => "Lumière".into(), "hanabi" => "Hanabi".into(), "machi" => "Machi".into(), "metaphor" => "Metaphor".into(), "nebbia" => "Nebbia".into(), _ => current }
    };
    let open = view.heavy_menu_open == Some(2);
    let btn = Button::new("heavy-lyric-style")
        .custom(ButtonCustomVariant::new(cx).foreground(if open { white(0.96) } else { white(0.62) }).hover(white(0.08)).active(white(0.08)))
        .rounded_full()
        .label(current)
        .icon(Icon::new(IconName::ChevronDown).size(px(12.)))
        .tooltip(if zh { "重型舞台 · 歌词样式" } else { "Heavy stage lyric style" })
        .accessibility_label(if zh { "重型舞台 · 歌词样式" } else { "Heavy stage lyric style" })
        .on_click(cx.listener(move |view, _, _, cx| heavy_toggle_menu(view, 2, cx)))
        .into_any_element();
    heavy_menu_host(view, 2, btn, cx)
}
fn heavy_bg_style_button(view: &AppView, cx: &mut Context<AppView>) -> AnyElement {
    let zh = view.lang == Language::Chinese;
    let active = view.settings.floating.heavy_stage_style.clone();
    let label = match active.as_str() {
        "latent" => if zh { "隐现" } else { "Latent" },
        "common" => if zh { "通用" } else { "Common" },
        "monet" => if zh { "莫奈" } else { "Monet" },
        "nomand" => if zh { "漫游" } else { "Nomand" },
        "sora" => if zh { "空" } else { "Sora" },
        "url" => if zh { "自定义图片" } else { "URL Image" },
        _ => "Latent",
    };
    let open = view.heavy_menu_open == Some(1);
    let btn = Button::new("heavy-bg-style")
        .custom(ButtonCustomVariant::new(cx).foreground(if open { white(0.96) } else { white(0.62) }).hover(white(0.08)).active(white(0.08)))
        .rounded_full()
        .label(label)
        .icon(Icon::new(IconName::ChevronDown).size(px(12.)))
        .tooltip(if zh { "重型舞台 · 背景样式" } else { "Heavy stage background" })
        .accessibility_label(if zh { "重型舞台 · 背景样式" } else { "Heavy stage background" })
        .on_click(cx.listener(move |view, _, _, cx| heavy_toggle_menu(view, 1, cx)))
        .into_any_element();
    heavy_menu_host(view, 1, btn, cx)
}

fn heavy_toggle_menu(view: &mut AppView, which: u8, cx: &mut Context<AppView>) {
    view.np_move_at = Instant::now();
    if let Some(at) = view.heavy_menu_closed_at.take() {
        let same = view.heavy_menu_closed_for == Some(which);
        view.heavy_menu_closed_for = None;
        if same && at.elapsed().as_millis() < 400 {
            view.heavy_menu_open = None;
            view.push_heavy_rect();
            cx.notify();
            return;
        }
    }
    let next = if view.heavy_menu_open == Some(which) { None } else { Some(which) };
    view.heavy_menu_open = next;
    view.heavy_tune_panel = false;
    view.push_heavy_rect();
    cx.notify();
}

/// Anchor a custom translucent menu to the trigger that opened it. The menu
/// lives inside a tight relative wrapper so it always drops directly below its
/// own button instead of overlapping the chrome or the stage content.
fn heavy_menu_host(view: &AppView, which: u8, btn: AnyElement, cx: &mut Context<AppView>) -> AnyElement {
    let open = view.heavy_menu_open == Some(which);
    div().relative().child(btn).when(open, |host| {
        host.child(
            div()
                .absolute()
                .top(px(30.))
                .left(relative(0.5))
                .ml(px(-116.))
                .w(px(232.))
                .occlude()
                .on_mouse_down_out(cx.listener(move |view, _, _, cx| {
                    if view.heavy_menu_open == Some(which) {
                        view.heavy_menu_open = None;
                        view.heavy_menu_closed_at = Some(std::time::Instant::now());
                        view.heavy_menu_closed_for = Some(which);
                        view.np_move_at = std::time::Instant::now();
                        view.push_heavy_rect();
                        cx.notify();
                    }
                }))
                .child(heavy_tab_menu(view, cx)),
        )
    }).into_any_element()
}
fn heavy_tab_menu(view: &AppView, cx: &mut Context<AppView>) -> AnyElement {
    let zh = view.lang == Language::Chinese;
    let f = view.settings.floating.clone();
    let mut rows: Vec<AnyElement> = Vec::new();
    let mut add = |rows: &mut Vec<AnyElement>, label: String, selected: bool, action: &'static str, value: String| {
        let id = SharedString::from(format!("hmenu-{action}-{value}"));
        rows.push(div().id(id.clone()).w_full().px(px(8.)).py(px(5.)).rounded(px(6.)).cursor_pointer()
            .text_size(px(12.)).text_color(if selected { white(0.98) } else { white(0.82) })
            .when(selected, |d| d.bg(white(0.14)))
            .hover(|d| d.bg(white(0.10)))
            .on_click(cx.listener(move |view, _, _, cx| {
                match action {
                    "bg" => view.settings.floating.heavy_stage_style = value.clone(),
                    "lyric" => view.settings.floating.heavy_stage_lyrics_style = value.clone(),
                    "scale" => view.settings.floating.heavy_stage_render_scale = value.parse::<f32>().unwrap_or(1.0),
                    "aa" => view.settings.floating.heavy_stage_antialias = value.clone(),
                    "fps" => view.settings.floating.heavy_stage_fps = value.parse::<u32>().unwrap_or(60),
                    _ => {}
                }
                view.settings.save();
                view.heavy_menu_open = None;
                view.np_move_at = std::time::Instant::now();
                view.push_heavy_rect();
                cx.notify();
            }))
            .child(div().child(SharedString::from(label))).into_any_element());
    };
    match view.heavy_menu_open {
        Some(1) => {
            for (id, en, zh_label) in [("latent", "Latent", "隐现"), ("common", "Common", "通用"), ("monet", "Monet", "莫奈"), ("nomand", "Nomand", "漫游"), ("sora", "Sora", "空"), ("url", "URL Image", "自定义图片")] {
                add(&mut rows, if zh { zh_label.to_string() } else { en.to_string() }, f.heavy_stage_style == id, "bg", id.to_string());
            }
        }
        Some(2) => {
            let all = [("classic", "Classic · Luminous", "经典 · 流光"), ("sonnet", "Sonnet", "商籁"), ("tune", "Tune", "律动"), ("still", "Still", "静帧"), ("tempera", "Tempera", "蛋彩"), ("tilt", "Tilt", "倾斜"), ("partita", "Partita", "云阶"), ("fume", "Fume", "烟雾"), ("claddagh", "Claddagh", "克拉达"), ("monet", "Monet", "莫奈"), ("pendolo", "Pendolo", "钟摆"), ("cappella", "Cappella", "卡佩拉"), ("diorama", "Diorama", "镜台"), ("cadenza", "Cadenza", "华彩"), ("lumiere", "Lumière", "绘光"), ("hanabi", "Hanabi", "花火"), ("machi", "Machi", "町景"), ("metaphor", "Metaphor", "隐喻"), ("nebbia", "Nebbia", "雾笺")];
            for (id, en, zh_label) in all {
                if !crate::settings::heavy_style_on(&f, id) { continue; }
                add(&mut rows, if zh { zh_label.to_string() } else { en.to_string() }, f.heavy_stage_lyrics_style == id, "lyric", id.to_string());
            }
            // Community visualizer mods installed from the Folia market.
            for m in crate::folia_mods::style_modes() {
                add(&mut rows, if zh { m.label_zh } else { m.label_en }, f.heavy_stage_lyrics_style == m.mode_id, "lyric", m.mode_id);
            }
        }
        Some(4) => {
            rows.push(div().px(px(8.)).pt(px(2.)).text_size(px(10.5)).text_color(white(0.55)).child(if zh { "渲染分辨率" } else { "Resolution" }).into_any_element());
            for (v, en, z) in [("0.5", "50%", "50%"), ("0.75", "75%", "75%"), ("1", "100%", "100%"), ("1.5", "150%", "150%")] {
                add(&mut rows, t_ratio(en, z, zh), (f.heavy_stage_render_scale - v.parse::<f32>().unwrap_or(1.0)).abs() < 0.01, "scale", v.to_string());
            }
            rows.push(div().px(px(8.)).pt(px(4.)).text_size(px(10.5)).text_color(white(0.55)).child(if zh { "抗锯齿" } else { "Antialias" }).into_any_element());
            for (v, en, z) in [("auto", "Auto", "自动"), ("on", "On", "开启"), ("off", "Off", "关闭")] {
                add(&mut rows, if zh { z.to_string() } else { en.to_string() }, f.heavy_stage_antialias == v, "aa", v.to_string());
            }
            rows.push(div().px(px(8.)).pt(px(4.)).text_size(px(10.5)).text_color(white(0.55)).child(if zh { "帧率" } else { "Frame rate" }).into_any_element());
            for v in [24u32, 30, 45, 60] {
                add(&mut rows, format!("{v} FPS"), f.heavy_stage_fps == v, "fps", v.to_string());
            }
        }
        _ => {}
    }
    // Fixed-surface wrapper: the rounded panel, border and background stay
    // put while the inner list scrolls under them, so all four corners remain
    // visible at every scroll offset (rounding on the scrolling element itself
    // used to scroll its top/bottom corners out of view). The right gutter
    // keeps rows clear of the scrollbar.
    v_flex()
        .w_full()
        .max_h(px(400.))
        .rounded(px(10.))
        .bg(crate::sidebar::ink(40, 40, 44, 0.64))
        .border(px(1.))
        .border_color(white(0.16))
        .overflow_hidden()
        .p(px(6.))
        .child(
            v_flex()
                .w_full()
                .max_h(px(386.))
                .overflow_y_scrollbar()
                .gap(px(2.))
                .pr(px(crate::scrollbar::GUTTER))
                .children(rows),
        )
        .into_any_element()
}

fn t_ratio(en: &str, z: &str, zh: bool) -> String { if zh { z.to_string() } else { en.to_string() } }
fn heavy_tune_button(view: &mut AppView, height: f32, window: &mut Window, cx: &mut Context<AppView>) -> AnyElement {
    let zh = view.lang == Language::Chinese;
    let open = view.heavy_tune_panel;
    let btn = Button::new("heavy-tune")
        .custom(
            ButtonCustomVariant::new(cx)
                .foreground(if open { white(0.96) } else { white(0.65) })
                .hover(white(0.10))
                .active(white(0.10)),
        )
        .rounded_full()
        .label(if zh { "调节" } else { "Tune" })
        .icon(Icon::new(if open { IconName::ChevronRight } else { IconName::ChevronDown }).size(px(12.)))
        .tooltip(if zh { "舞台调节面板" } else { "Stage tune panel" })
        .accessibility_label(if zh { "舞台调节面板" } else { "Stage tune panel" })
        .on_click(cx.listener(move |view, _, _, cx| {
            if let Some(at) = view.heavy_tune_closed_at.take() {
                if at.elapsed().as_millis() < 400 {
                    view.push_heavy_rect();
                    cx.notify();
                    return;
                }
            }
            view.heavy_tune_panel = !view.heavy_tune_panel;
            view.heavy_menu_open = None;
            view.np_move_at = Instant::now();
            view.push_heavy_rect();
            cx.notify();
        }))
        .into_any_element();
    let panel_h = (height - 195.0).max(260.0);
    div().relative().child(btn).when(open, |host| {
        host.child(
            div()
                .absolute()
                .top(px(30.))
                .left(relative(0.5))
                .ml(px(-172.))
                .w(px(344.))
                .h(px(panel_h))
                .occlude()
                .on_mouse_down_out(cx.listener(|view, _, _, cx| {
                    if view.heavy_tune_panel {
                        view.heavy_tune_panel = false;
                        view.heavy_tune_closed_at = Some(std::time::Instant::now());
                        view.np_move_at = std::time::Instant::now();
                        view.push_heavy_rect();
                        cx.notify();
                    }
                }))
                .child(heavy_tune_panel(view, window, cx)),
        )
    }).into_any_element()
}

fn tune_num_row<F>(
    edit_key: &Option<String>,
    input: &gpui::Entity<gpui_kit::component::input::InputState>,
    window: &mut Window,
    label: &str,
    value: f32,
    min: f32,
    max: f32,
    step: f32,
    zh: bool,
    on_set: F,
    cx: &mut Context<AppView>,
) -> AnyElement
where
    F: Fn(&mut crate::settings::FloatingSettings, f32) + Clone + 'static,
{
    let set_lo = on_set.clone();
    let set_hi = on_set.clone();
    let set_edit = on_set;
    let editing = edit_key.as_deref() == Some(label);
    let fmt = if (value - value.round()).abs() < 0.005 {
        format!("{value:.0}")
    } else {
        format!("{value:.2}")
    };
    let bright = |cx: &mut Context<AppView>| {
        ButtonCustomVariant::new(cx)
            .foreground(white(0.95))
            .hover(white(0.26))
            .active(white(0.34))
    };
    let value_el: AnyElement = if editing {
        let input = input.clone();
        div()
            .w(px(62.))
            .px(px(6.))
            .py(px(2.))
            .rounded(px(5.))
            .bg(white(0.18))
            .border(px(1.))
            .border_color(white(0.45))
            .child(gpui_kit::component::input::Input::new(&input).w_full().text_size(px(12.)).text_align(gpui::TextAlign::Center))
            .into_any_element()
    } else {
        let set_edit = set_edit.clone();
        let label_owned = label.to_string();
        div()
            .w(px(62.))
            .id(SharedString::from(format!("tune-val-{label}")))
            .py(px(3.))
            .rounded(px(5.))
            .bg(white(0.24))
            .text_center()
            .text_size(px(12.))
            .text_color(white(0.98))
            .cursor_pointer()
            .hover(|s| s.bg(white(0.24)))
            .child(SharedString::from(fmt))
            .on_click(cx.listener(move |view, _, window, cx| {
                view.heavy_tune_key = Some(label_owned.clone());
                view.heavy_tune_text_key = None;
                view.heavy_tune_text_set = None;
                let set_edit = set_edit.clone();
                view.heavy_tune_set = Some(Box::new(move |s, v| set_edit(s, v)));
                let input = view.heavy_tune_input.clone();
                let raw = if (value - value.round()).abs() < 0.005 { format!("{value:.0}") } else { format!("{value:.2}") };
                input.update(cx, |state, cx| state.set_value(raw, window, cx));
                window.focus(&input.focus_handle(cx), cx);
                cx.notify();
            }))
            .into_any_element()
    };
    let _ = window;
    h_flex()
        .gap(px(6.))
        .items_center()
        .justify_between()
        .child(div().flex_1().min_w_0().text_size(px(12.)).text_color(white(0.86)).child(SharedString::from(label.to_string())))
        .child(
            Button::new(SharedString::from(format!("tune-dec-{label}")))
                .custom(bright(cx))
                .bg(white(0.24))
                .rounded(px(6.))
                .label("−")
                .on_click(cx.listener(move |view, _, _, cx| {
                    let next = (value - step).clamp(min, max);
                    set_lo(&mut view.settings.floating, next);
                    view.settings.save();
                    cx.notify();
                })),
        )
        .child(value_el)
        .child(
            Button::new(SharedString::from(format!("tune-inc-{label}")))
                .custom(bright(cx))
                .bg(white(0.24))
                .rounded(px(6.))
                .label("+")
                .on_click(cx.listener(move |view, _, _, cx| {
                    let next = (value + step).clamp(min, max);
                    set_hi(&mut view.settings.floating, next);
                    view.settings.save();
                    cx.notify();
                })),
        )
        .into_any_element()
}

fn tune_text_row<F>(
    edit_key: &Option<String>,
    input: &gpui::Entity<gpui_kit::component::input::InputState>,
    window: &mut Window,
    label: &str,
    value: &str,
    zh: bool,
    on_set: F,
    cx: &mut Context<AppView>,
) -> AnyElement
where
    F: Fn(&mut crate::settings::FloatingSettings, String) + Clone + 'static,
{
    let set_edit = on_set;
    let editing = edit_key.as_deref() == Some(label);
    let value_el: AnyElement = if editing {
        let input = input.clone();
        div()
            .w(px(92.))
            .px(px(6.))
            .py(px(2.))
            .rounded(px(5.))
            .bg(white(0.18))
            .border(px(1.))
            .border_color(white(0.45))
            .child(gpui_kit::component::input::Input::new(&input).w_full().text_size(px(12.)).text_align(gpui::TextAlign::Center))
            .into_any_element()
    } else {
        let set_edit = set_edit.clone();
        let label_owned = label.to_string();
        let value_owned = value.to_string();
        div()
            .w(px(92.))
            .id(SharedString::from(format!("tune-text-{label}")))
            .py(px(3.))
            .px(px(6.))
            .rounded(px(5.))
            .bg(white(0.24))
            .text_center()
            .text_size(px(12.))
            .text_color(white(0.98))
            .cursor_pointer()
            .hover(|s| s.bg(white(0.24)))
            .child(SharedString::from(value.to_string()))
            .on_click(cx.listener(move |view, _, window, cx| {
                view.heavy_tune_key = None;
                view.heavy_tune_set = None;
                view.heavy_tune_text_key = Some(label_owned.clone());
                let set_edit = set_edit.clone();
                view.heavy_tune_text_set = Some(Box::new(move |s, v| set_edit(s, v.to_string())));
                let input = view.heavy_tune_input.clone();
                input.update(cx, |state, cx| state.set_value(value_owned.clone(), window, cx));
                window.focus(&input.focus_handle(cx), cx);
                cx.notify();
            }))
            .into_any_element()
    };
    let _ = (window, zh);
    h_flex()
        .gap(px(6.))
        .items_center()
        .justify_between()
        .child(div().flex_1().min_w_0().text_size(px(12.)).text_color(white(0.86)).child(SharedString::from(label.to_string())))
        .child(value_el)
        .into_any_element()
}
fn tune_switch_row<F>(
    label: &str,
    value: bool,
    zh: bool,
    on_set: F,
    cx: &mut Context<AppView>,
) -> AnyElement
where
    F: Fn(&mut crate::settings::FloatingSettings, bool) + Clone + 'static,
{
    let set_on = on_set.clone();
    let set_off = on_set;
    h_flex()
        .gap(px(6.))
        .items_center()
        .justify_between()
        .child(div().flex_1().min_w_0().text_size(px(12.)).text_color(white(0.92)).child(SharedString::from(label.to_string())))
        .child(
            Button::new(SharedString::from(format!("tune-on-{label}")))
                .when(value, |b| b.primary())
                .when(!value, |b| b.ghost())
                .label(if zh { "开" } else { "On" })
                .on_click(cx.listener(move |view, _, _, cx| {
                    set_on(&mut view.settings.floating, true);
                    view.settings.save();
                    cx.notify();
                })),
        )
        .child(
            Button::new(SharedString::from(format!("tune-off-{label}")))
                .when(!value, |b| b.primary())
                .when(value, |b| b.ghost())
                .label(if zh { "关" } else { "Off" })
                .on_click(cx.listener(move |view, _, _, cx| {
                    set_off(&mut view.settings.floating, false);
                    view.settings.save();
                    cx.notify();
                })),
        )
        .into_any_element()
}

fn tune_choice_row<F>(
    label: &str,
    value: &str,
    options: &[(&'static str, &'static str, &'static str)],
    zh: bool,
    on_set: F,
    cx: &mut Context<AppView>,
) -> AnyElement
where
    F: Fn(&mut crate::settings::FloatingSettings, String) + Clone + 'static,
{
    let mut buttons: Vec<AnyElement> = Vec::new();
    for (id, en, zh_label) in options {
        let set = on_set.clone();
        let id_owned = id.to_string();
        buttons.push(
            Button::new(SharedString::from(format!("tune-ch-{label}-{id}")))
                .when(value == *id, |b| b.primary())
                .when(value != *id, |b| b.ghost())
                .label(SharedString::from(if zh { *zh_label } else { *en }))
                .on_click(cx.listener(move |view, _, _, cx| {
                    set(&mut view.settings.floating, id_owned.clone());
                    view.settings.save();
                    cx.notify();
                }))
                .into_any_element(),
        );
    }
    v_flex()
        .gap(px(4.))
        .child(div().text_size(px(12.)).text_color(white(0.92)).child(SharedString::from(label.to_string())))
        .child(h_flex().flex_wrap().gap(px(4.)).items_center().children(buttons))
        .into_any_element()
}

fn tune_def_row(
    def: crate::settings::HvParamDef,
    style: &str,
    f: &crate::settings::FloatingSettings,
    edit_key: &Option<String>,
    tune_input: &gpui::Entity<gpui_kit::component::input::InputState>,
    window: &mut Window,
    zh: bool,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let full_key = format!("{style}:{}", def.key);
    let label = if zh { def.zh } else { def.en };
    if def.options.is_empty() {
        let val = crate::settings::hv_get(&f.heavy_stage_params, style, def.key);
        let range = def.max - def.min;
        let step = if def.key == "particleDensity" { 24.0 }
            else if def.key == "backgroundParticleCircumference" { 2.0 }
            else if range <= 3.0 { 0.05 }
            else if range <= 10.0 { 0.1 }
            else { 1.0 };
        let key_owned = full_key.clone();
        return tune_num_row(edit_key, tune_input, window, label, val, def.min, def.max, step, zh, move |s, v| {
            s.heavy_stage_params.insert(key_owned.clone(), v);
        }, cx);
    }
    let cur = crate::settings::hv_get(&f.heavy_stage_params, style, def.key).round().max(0.0) as usize;
    let mut buttons: Vec<AnyElement> = Vec::new();
    for (i, opt) in def.options.iter().enumerate() {
        let key_owned = full_key.clone();
        let shown = match *opt { "Off" => if zh { "关" } else { "Off" }, "On" => if zh { "开" } else { "On" }, other => other };
        buttons.push(
            Button::new(SharedString::from(format!("tune-def-{}-{i}", def.key)))
                .when(cur == i, |b| b.primary())
                .when(cur != i, |b| b.ghost())
                .label(SharedString::from(shown.to_string()))
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.settings.floating.heavy_stage_params.insert(key_owned.clone(), i as f32);
                    view.settings.save();
                    cx.notify();
                }))
                .into_any_element(),
        );
    }
    v_flex()
        .gap(px(4.))
        .child(div().text_size(px(12.)).text_color(white(0.92)).child(SharedString::from(label.to_string())))
        .child(h_flex().flex_wrap().gap(px(4.)).items_center().children(buttons))
        .into_any_element()
}

/// In-stage Folia parameter panel. Shown over the transparent Now Playing viewport
/// when the "Tune" button in the tab bar is toggled on; every control writes the same
/// per-style settings the heavy stage pushes to Folia's visualizerTunings.
/// Rows for tuning descriptors contributed by Folia community mods (either a
/// visualizer mod's own settings or a tuning mod targeting a builtin style).
fn tune_mod_param_rows(
    params: Vec<crate::folia_mods::ModParam>,
    style: &str,
    f: &crate::settings::FloatingSettings,
    edit_key: &Option<String>,
    text_edit_key: &Option<String>,
    tune_input: &gpui::Entity<gpui_kit::component::input::InputState>,
    window: &mut Window,
    zh: bool,
    cx: &mut Context<AppView>,
) -> Vec<AnyElement> {
    let mut rows: Vec<AnyElement> = Vec::new();
    rows.push(
        div()
            .pt(px(4.))
            .text_size(px(11.))
            .font_semibold()
            .text_color(white(0.7))
            .child(SharedString::from(if zh { "插件扩展参数" } else { "Plugin tuning" }))
            .into_any_element(),
    );
    for p in params {
        let full = format!("{style}:{}", p.key);
        let label = if zh && !p.label_zh.is_empty() {
            p.label_zh.clone()
        } else if !p.label_en.is_empty() {
            p.label_en.clone()
        } else {
            p.key.clone()
        };
        match p.kind.as_str() {
            "boolean" => {
                let cur = f.heavy_stage_params.get(&full).copied().unwrap_or(p.default) > 0.5;
                let key = full.clone();
                rows.push(tune_switch_row(&label, cur, zh, move |s, v| {
                    s.heavy_stage_params.insert(key.clone(), if v { 1.0 } else { 0.0 });
                }, cx));
            }
            "select" if !p.options.is_empty() => {
                let idx = f.heavy_stage_params.get(&full).copied().unwrap_or(p.default).round().max(0.0) as usize;
                let cur_val = p.options.get(idx.min(p.options.len() - 1)).map(|o| o.0.clone()).unwrap_or_else(|| p.default_str.clone());
                let mut buttons: Vec<AnyElement> = Vec::new();
                for (oi, (oval, oz, oe)) in p.options.iter().enumerate() {
                    let key = full.clone();
                    let oid = oval.clone();
                    buttons.push(
                        Button::new(SharedString::from(format!("tune-mod-{}-{}-{}", style, p.key, oi)))
                            .when(cur_val == *oval, |b| b.primary())
                            .when(cur_val != *oval, |b| b.ghost())
                            .label(SharedString::from(if zh { oz.clone() } else { oe.clone() }))
                            .on_click(cx.listener(move |view, _, _, cx| {
                                view.settings.floating.heavy_stage_params.insert(key.clone(), oi as f32);
                                let _ = oid;
                                view.settings.save();
                                cx.notify();
                            }))
                            .into_any_element(),
                    );
                }
                rows.push(
                    v_flex()
                        .gap(px(4.))
                        .child(div().text_size(px(12.)).text_color(white(0.92)).child(SharedString::from(label)))
                        .child(h_flex().flex_wrap().gap(px(4.)).items_center().children(buttons))
                        .into_any_element(),
                );
            }
            "color" | "text" => {
                let cur = f.heavy_stage_text_params.get(&full).cloned().unwrap_or_else(|| p.default_str.clone());
                let key = full.clone();
                rows.push(tune_text_row(text_edit_key, tune_input, window, &label, &cur, zh, move |s, v| {
                    s.heavy_stage_text_params.insert(key.clone(), v);
                }, cx));
            }
            _ => {
                let cur = f.heavy_stage_params.get(&full).copied().unwrap_or(p.default);
                let step = if p.step > 0.0 { p.step } else { (p.max - p.min).abs().max(0.01) / 100.0 };
                let min = if p.min <= p.max { p.min } else { p.max - 1.0 };
                let max = if p.max > p.min { p.max } else { p.min + 1.0 };
                let key = full.clone();
                rows.push(tune_num_row(edit_key, tune_input, window, &label, cur, min, max, step, zh, move |s, v| {
                    s.heavy_stage_params.insert(key.clone(), v);
                }, cx));
            }
        }
    }
    rows
}

fn heavy_tune_panel(view: &mut AppView, window: &mut Window, cx: &mut Context<AppView>) -> AnyElement {
    let edit_key = view.heavy_tune_key.clone();
    let text_edit_key = view.heavy_tune_text_key.clone();
    let tune_input = view.heavy_tune_input.clone();
    let zh = view.lang == Language::Chinese;
    let f = view.settings.floating.clone();
    let style = f.heavy_stage_lyrics_style.clone();
    let style_title: String = match style.as_str() {
        "classic" => "Classic · 流光".to_string(), "sonnet" => "Sonnet · 商籁".to_string(), "tune" => "Tune · 律动".to_string(),
        "still" => "Still · 静帧".to_string(), "tempera" => "Tempera · 蛋彩".to_string(), "tilt" => "Tilt · 倾斜".to_string(),
        "partita" => "Partita · 云阶".to_string(), "fume" => "Fume · 烟雾".to_string(), "claddagh" => "Claddagh · 克拉达".to_string(),
        "monet" => "Monet · 莫奈".to_string(), "pendolo" => "Pendolo · 钟摆".to_string(), "cappella" => "Cappella · 卡佩拉".to_string(),
        "diorama" => "Diorama · 镜台".to_string(), "cadenza" => "Cadenza · 华彩".to_string(), "lumiere" => "Lumière · 绘光".to_string(),
        "hanabi" => "Hanabi · 花火".to_string(), "machi" => "Machi · 町景".to_string(), "metaphor" => "Metaphor · 隐喻".to_string(),
        "nebbia" => "Nebbia · 雾笺".to_string(),
        other => crate::folia_mods::style_modes()
            .into_iter()
            .find(|m| m.mode_id == other)
            .map(|m| if zh { m.label_zh } else { m.label_en })
            .unwrap_or_else(|| "Folia".to_string()),
    };
    let mut rows: Vec<AnyElement> = Vec::new();
    rows.push(div().text_size(px(13.)).text_color(white(0.95)).child(SharedString::from(format!("{} · {}", if zh { "调节" } else { "Tune" }, style_title))).into_any_element());
    rows.push(tune_num_row(&edit_key, &tune_input, window, if zh { "整体缩放" } else { "Scale" }, f.heavy_stage_scale, 0.6, 1.8, 0.05, zh, |s, v| s.heavy_stage_scale = v, cx));
    rows.push(tune_choice_row(if zh { "动画强度" } else { "Animation" }, &f.heavy_stage_animation, &[("calm", "Calm", "平静"), ("normal", "Normal", "标准"), ("chaotic", "Active", "活跃")], zh, |s, v| s.heavy_stage_animation = v, cx));
    rows.push(tune_switch_row(if zh { "显示翻译" } else { "Translation" }, f.heavy_stage_translation, zh, |s, v| s.heavy_stage_translation = v, cx));

    match style.as_str() {
        "claddagh" => {
            rows.push(tune_num_row(&edit_key, &tune_input, window, "聚焦缩放 / Focus", f.heavy_claddagh_focus_scale, 0.0, 1.5, 0.05, zh, |s, v| s.heavy_claddagh_focus_scale = v, cx));
            rows.push(tune_num_row(&edit_key, &tune_input, window, "圆环半径 / Radius", f.heavy_claddagh_radius_scale, 0.5, 1.5, 0.05, zh, |s, v| s.heavy_claddagh_radius_scale = v, cx));
            rows.push(tune_num_row(&edit_key, &tune_input, window, "椭圆倾角 / Tilt", f.heavy_claddagh_ellipse_tilt, 0.0, 60.0, 1.0, zh, |s, v| s.heavy_claddagh_ellipse_tilt = v, cx));
            rows.push(tune_num_row(&edit_key, &tune_input, window, "圆心 X / Ring X", f.heavy_claddagh_pos_x, -40.0, 40.0, 1.0, zh, |s, v| s.heavy_claddagh_pos_x = v, cx));
            rows.push(tune_num_row(&edit_key, &tune_input, window, "圆心 Y / Ring Y", f.heavy_claddagh_pos_y, -40.0, 40.0, 1.0, zh, |s, v| s.heavy_claddagh_pos_y = v, cx));
            rows.push(tune_num_row(&edit_key, &tune_input, window, "字距 / Spacing", f.heavy_claddagh_spacing, -5.0, 20.0, 0.5, zh, |s, v| s.heavy_claddagh_spacing = v, cx));
            rows.push(tune_switch_row("显示轴线 / Axis Line", f.heavy_claddagh_axis_line, zh, |s, v| s.heavy_claddagh_axis_line = v, cx));
            rows.push(tune_switch_row("圆环翻译 / Ring Translation", f.heavy_claddagh_translation, zh, |s, v| s.heavy_claddagh_translation = v, cx));
            rows.push(tune_num_row(&edit_key, &tune_input, window, "翻译缩放 / Tr. Scale", f.heavy_claddagh_translation_scale, 0.5, 2.0, 0.05, zh, |s, v| s.heavy_claddagh_translation_scale = v, cx));
            rows.push(tune_num_row(&edit_key, &tune_input, window, "翻译字距 / Tr. Spacing", f.heavy_claddagh_translation_spacing, -5.0, 20.0, 0.5, zh, |s, v| s.heavy_claddagh_translation_spacing = v, cx));
        }
        "classic" => {
            rows.push(tune_switch_row("逐词旋转 / Word Rotation", f.heavy_classic_word_rotation, zh, |s, v| s.heavy_classic_word_rotation = v, cx));
            rows.push(tune_num_row(&edit_key, &tune_input, window, "呼吸浮动 / Breath Float", f.heavy_classic_breath_float, 0.0, 2.0, 0.05, zh, |s, v| s.heavy_classic_breath_float = v, cx));
            rows.push(tune_num_row(&edit_key, &tune_input, window, "词间距 / Word Spacing", f.heavy_classic_word_spacing, 0.0, 2.0, 0.05, zh, |s, v| s.heavy_classic_word_spacing = v, cx));
            rows.push(tune_switch_row("旧版布局 / Legacy Layout", f.heavy_classic_legacy_layout, zh, |s, v| s.heavy_classic_legacy_layout = v, cx));
            rows.push(tune_switch_row("防重叠 / Avoid Overlap", f.heavy_classic_avoid_overlap, zh, |s, v| s.heavy_classic_avoid_overlap = v, cx));
            rows.push(tune_switch_row("手写笔画 / Handwriting", f.heavy_classic_handwriting, zh, |s, v| s.heavy_classic_handwriting = v, cx));
        }
        "cadenza" => {
            rows.push(tune_num_row(&edit_key, &tune_input, window, "字号缩放 / Font Scale", f.heavy_cadenza_font_scale, 0.4, 3.0, 0.02, zh, |s, v| s.heavy_cadenza_font_scale = v, cx));
            rows.push(tune_num_row(&edit_key, &tune_input, window, "宽度占比 / Width Ratio", f.heavy_cadenza_width_ratio, 0.2, 1.0, 0.02, zh, |s, v| s.heavy_cadenza_width_ratio = v, cx));
            rows.push(tune_num_row(&edit_key, &tune_input, window, "动态强度 / Motion", f.heavy_cadenza_motion, 0.0, 2.0, 0.05, zh, |s, v| s.heavy_cadenza_motion = v, cx));
            rows.push(tune_num_row(&edit_key, &tune_input, window, "辉光 / Glow", f.heavy_cadenza_glow, 0.0, 2.0, 0.05, zh, |s, v| s.heavy_cadenza_glow = v, cx));
            rows.push(tune_num_row(&edit_key, &tune_input, window, "光束 / Beam", f.heavy_cadenza_beam, 0.0, 2.0, 0.05, zh, |s, v| s.heavy_cadenza_beam = v, cx));
            rows.push(tune_switch_row("手写笔画 / Handwriting", f.heavy_cadenza_handwriting, zh, |s, v| s.heavy_cadenza_handwriting = v, cx));
        }
        "partita" => {
            rows.push(tune_switch_row("参考线 / Guide Lines", f.heavy_partita_guide_lines, zh, |s, v| s.heavy_partita_guide_lines = v, cx));
            rows.push(tune_switch_row("语义排版 / Semantic Layout", f.heavy_partita_semantic, zh, |s, v| s.heavy_partita_semantic = v, cx));
            rows.push(tune_num_row(&edit_key, &tune_input, window, "错落最小 / Stagger Min", f.heavy_partita_stagger_min, 0.0, 200.0, 2.0, zh, |s, v| s.heavy_partita_stagger_min = v, cx));
            rows.push(tune_num_row(&edit_key, &tune_input, window, "错落最大 / Stagger Max", f.heavy_partita_stagger_max, 0.0, 300.0, 2.0, zh, |s, v| s.heavy_partita_stagger_max = v, cx));
            rows.push(tune_switch_row("防重叠 / Avoid Overlap", f.heavy_partita_avoid_overlap, zh, |s, v| s.heavy_partita_avoid_overlap = v, cx));
            rows.push(tune_switch_row("手写笔画 / Handwriting", f.heavy_partita_handwriting, zh, |s, v| s.heavy_partita_handwriting = v, cx));
        }
        "fume" => {
            rows.push(tune_num_row(&edit_key, &tune_input, window, "对象不透明度 / Object Opacity", f.heavy_fume_bg_object_opacity, 0.0, 1.0, 0.02, zh, |s, v| s.heavy_fume_bg_object_opacity = v, cx));
            rows.push(tune_num_row(&edit_key, &tune_input, window, "文字停留 / Text Hold", f.heavy_fume_text_hold, 0.0, 2.0, 0.05, zh, |s, v| s.heavy_fume_text_hold = v, cx));
            rows.push(tune_choice_row("镜头模式 / Camera", &f.heavy_fume_camera_mode, &[("smooth", "Smooth", "平滑"), ("stepped", "Stepped", "阶梯")], zh, |s, v| s.heavy_fume_camera_mode = v, cx));
            rows.push(tune_num_row(&edit_key, &tune_input, window, "镜头速度 / Camera Speed", f.heavy_fume_camera_speed, 0.0, 3.0, 0.05, zh, |s, v| s.heavy_fume_camera_speed = v, cx));
            rows.push(tune_num_row(&edit_key, &tune_input, window, "辉光 / Glow", f.heavy_fume_glow, 0.0, 2.0, 0.05, zh, |s, v| s.heavy_fume_glow = v, cx));
            rows.push(tune_num_row(&edit_key, &tune_input, window, "主体缩放 / Hero Scale", f.heavy_fume_hero_scale, 0.3, 2.0, 0.05, zh, |s, v| s.heavy_fume_hero_scale = v, cx));
            rows.push(tune_switch_row("隐藏印刷符号 / Hide Symbols", f.heavy_fume_hide_symbols, zh, |s, v| s.heavy_fume_hide_symbols = v, cx));
            rows.push(tune_switch_row("禁用几何背景 / No Geo BG", f.heavy_fume_disable_geo_bg, zh, |s, v| s.heavy_fume_disable_geo_bg = v, cx));
            rows.push(tune_switch_row("手写笔画 / Handwriting", f.heavy_fume_handwriting, zh, |s, v| s.heavy_fume_handwriting = v, cx));
        }
        "cappella" => {
            rows.push(tune_switch_row("表情消息 / Emo Messages", f.heavy_cappella_emo_messages, zh, |s, v| s.heavy_cappella_emo_messages = v, cx));
            rows.push(tune_choice_row("表情包来源 / Emoji Pack", &f.heavy_cappella_emoji_source, &[("builtin", "Built-in", "内置"), ("custom", "Custom", "自定义")], zh, |s, v| s.heavy_cappella_emoji_source = v, cx));
            rows.push(tune_choice_row("头像来源 / Avatar", &f.heavy_cappella_avatar_source, &[("cover", "Cover", "封面"), ("builtin", "Built-in", "内置"), ("color", "Color", "纯色"), ("custom", "Custom", "自定义")], zh, |s, v| s.heavy_cappella_avatar_source = v, cx));
        }
        "tilt" => {
            rows.push(tune_num_row(&edit_key, &tune_input, window, "分裂概率 / Split", f.heavy_tilt_split, 0.0, 1.0, 0.05, zh, |s, v| s.heavy_tilt_split = v, cx));
            rows.push(tune_num_row(&edit_key, &tune_input, window, "倾斜样式概率 / Tilt Style", f.heavy_tilt_style, 0.0, 1.0, 0.05, zh, |s, v| s.heavy_tilt_style = v, cx));
            rows.push(tune_choice_row("配色方案 / Color Scheme", &f.heavy_tilt_color_scheme, &[("default", "Default", "默认"), ("swap", "Swap", "互换"), ("accentAll", "Accent All", "全强调色"), ("primaryAll", "Primary All", "全主色")], zh, |s, v| s.heavy_tilt_color_scheme = v, cx));
        }
        "tune" => {
            rows.push(tune_choice_row("角色 / Character", &f.heavy_tune_character, &[("original", "Original", "原创"), ("chatgpt", "ChatGPT", "ChatGPT"), ("claude", "Claude", "Claude"), ("deepseek", "DeepSeek", "DeepSeek"), ("gemini", "Gemini", "Gemini"), ("folia", "Folia", "Folia"), ("kimi", "Kimi", "Kimi"), ("glm", "GLM", "GLM")], zh, |s, v| s.heavy_tune_character = v, cx));
            rows.push(tune_choice_row("场景 / Scene", &f.heavy_tune_scene, &[("auto", "Auto", "自动"), ("flight", "Flight", "飞行"), ("hills", "Hills", "山丘"), ("room", "Room", "房间"), ("snow", "Snow", "雪地")], zh, |s, v| s.heavy_tune_scene = v, cx));
            rows.push(tune_switch_row("关键词着色 / Keyword Colors", f.heavy_tune_keyword_colors, zh, |s, v| s.heavy_tune_keyword_colors = v, cx));
        }
        "pendolo" => {
            rows.push(tune_num_row(&edit_key, &tune_input, window, "弧线半径 / Arc Radius", f.heavy_pendolo_arc_radius, 0.1, 1.0, 0.02, zh, |s, v| s.heavy_pendolo_arc_radius = v, cx));
            rows.push(tune_num_row(&edit_key, &tune_input, window, "弧线角度 / Arc Angle", f.heavy_pendolo_arc_angle, 20.0, 180.0, 2.0, zh, |s, v| s.heavy_pendolo_arc_angle = v, cx));
            rows.push(tune_num_row(&edit_key, &tune_input, window, "轮心 X / Wheel X", f.heavy_pendolo_center_x, -1.0, 1.0, 0.02, zh, |s, v| s.heavy_pendolo_center_x = v, cx));
            rows.push(tune_num_row(&edit_key, &tune_input, window, "轮心 Y / Wheel Y", f.heavy_pendolo_center_y, 0.0, 1.0, 0.02, zh, |s, v| s.heavy_pendolo_center_y = v, cx));
            rows.push(tune_num_row(&edit_key, &tune_input, window, "刻度灵敏度 / Snappiness", f.heavy_pendolo_tick_snappiness, 0.2, 6.0, 0.1, zh, |s, v| s.heavy_pendolo_tick_snappiness = v, cx));
            rows.push(tune_num_row(&edit_key, &tune_input, window, "聚焦缩放 / Active Scale", f.heavy_pendolo_active_scale, 0.5, 2.0, 0.05, zh, |s, v| s.heavy_pendolo_active_scale = v, cx));
            rows.push(tune_choice_row("齿轮装饰 / Gear Decor", &f.heavy_pendolo_gear_decor, &[("none", "None", "无"), ("subtle", "Subtle", "低调"), ("full", "Full", "完整")], zh, |s, v| s.heavy_pendolo_gear_decor = v, cx));
            rows.push(tune_switch_row("中心渐变 / Center Gradient", f.heavy_pendolo_center_gradient, zh, |s, v| s.heavy_pendolo_center_gradient = v, cx));
            rows.push(tune_switch_row("表盘封面 / Cover on Dial", f.heavy_pendolo_cover_watchface, zh, |s, v| s.heavy_pendolo_cover_watchface = v, cx));
            rows.push(tune_switch_row("线条辉光 / Line Glow", f.heavy_pendolo_line_glow, zh, |s, v| s.heavy_pendolo_line_glow = v, cx));
            rows.push(tune_switch_row("镜像布局 / Mirror Layout", f.heavy_pendolo_mirror_layout, zh, |s, v| s.heavy_pendolo_mirror_layout = v, cx));
            rows.push(tune_num_row(&edit_key, &tune_input, window, "表盘倾角 / Tilt", f.heavy_pendolo_tilt_deg, -60.0, 60.0, 2.0, zh, |s, v| s.heavy_pendolo_tilt_deg = v, cx));
            rows.push(tune_num_row(&edit_key, &tune_input, window, "倾斜轴向 / Tilt Axis", f.heavy_pendolo_tilt_axis_deg, -180.0, 180.0, 5.0, zh, |s, v| s.heavy_pendolo_tilt_axis_deg = v, cx));
            rows.push(tune_num_row(&edit_key, &tune_input, window, "视差深度 / Parallax", f.heavy_pendolo_parallax_depth, 0.0, 3.0, 0.05, zh, |s, v| s.heavy_pendolo_parallax_depth = v, cx));
            rows.push(tune_switch_row("轮心视角 / Hub View", f.heavy_pendolo_hub_view, zh, |s, v| s.heavy_pendolo_hub_view = v, cx));
            rows.push(tune_num_row(&edit_key, &tune_input, window, "相机高度 / Hub Height", f.heavy_pendolo_hub_view_height, 0.2, 4.0, 0.1, zh, |s, v| s.heavy_pendolo_hub_view_height = v, cx));
            rows.push(tune_num_row(&edit_key, &tune_input, window, "相机后退 / Hub Back", f.heavy_pendolo_hub_view_back, 0.0, 4.0, 0.1, zh, |s, v| s.heavy_pendolo_hub_view_back = v, cx));
        }
        _ => {
            if style.starts_with("mod:") {
                let params = crate::folia_mods::mod_params(&style);
                if params.is_empty() {
                    rows.push(div().text_size(px(11.)).text_color(white(0.55)).child(SharedString::from(if zh { "该社区样式没有声明可调参数；整体缩放、动画强度与翻译仍然生效。" } else { "This community style declares no tunables; shared scale, animation and translation still apply." })).into_any_element());
                } else {
                    rows.extend(tune_mod_param_rows(params, &style, &f, &edit_key, &text_edit_key, &tune_input, window, zh, cx));
                }            } else {
                let defs = crate::settings::hv_mode_defs(&style);
                if defs.is_empty() {
                    rows.push(div().text_size(px(11.)).text_color(white(0.55)).child(SharedString::from(if zh { "该样式没有独立专属参数；此处可调整体缩放、动画强度与翻译。" } else { "This style has no dedicated tuning; shared scale, animation and translation work here." })).into_any_element());
                } else {
                    for def in defs {
                        rows.push(tune_def_row(def, &style, &f, &edit_key, &tune_input, window, zh, cx));
                    }
                }
                let tuning_mods = crate::folia_mods::tuning_params_for_style(&style);
                if !tuning_mods.is_empty() {
                    rows.extend(tune_mod_param_rows(tuning_mods, &style, &f, &edit_key, &text_edit_key, &tune_input, window, zh, cx));
                }
            }
        }
    }

    v_flex()
        .size_full()
        .rounded(px(12.))
        .bg(crate::sidebar::ink(40, 40, 44, 0.64))
        .border(px(1.))
        .border_color(white(0.16))
        .overflow_hidden()
        .p(px(12.))
        .pr(px(8.))
        .gap(px(8.))
        .child(div().flex_1().min_h_0().overflow_y_scrollbar().pr(px(crate::scrollbar::GUTTER)).child(v_flex().gap(px(8.)).children(rows)))
        .into_any_element()
}

/// The units a line breaks into on the stage, as `stageUnits` splits a line:
/// its timed words, or, for a line with none, its words or a run of Chinese
/// or Japanese in pieces of about four characters.
fn stage_units(line: &Line) -> Vec<String> {
    if !line.words.is_empty() {
        return line.words.iter().map(|word| word.text.clone()).collect();
    }
    let text = line.text.trim();
    if text.is_empty() {
        return Vec::new();
    }
    if text.contains(char::is_whitespace) {
        return text
            .split_whitespace()
            .map(|word| {
                let lead = word.chars().next();
                match lead {
                    Some(c) if c.is_ascii_alphanumeric() => format!("{word} "),
                    _ => word.to_string(),
                }
            })
            .collect();
    }
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= 6 {
        return vec![text.to_string()];
    }
    let pieces = (chars.len() + 3) / 4;
    let each = (chars.len() + pieces - 1) / pieces;
    chars
        .chunks(each)
        .map(|chunk| chunk.iter().collect())
        .collect()
}

/// The timed words of a line, owned so a canvas closure can carry them.
#[derive(Clone)]
struct StageWord {
    text: String,
    start: Duration,
    end: Duration,
}

#[derive(Clone)]
struct StageLine {
    at: Duration,
    end: Duration,
    words: Vec<StageWord>,
}

fn stage_line_data(line: &Line) -> StageLine {
    let words: Vec<StageWord> = if !line.words.is_empty() {
        line.words
            .iter()
            .map(|word| StageWord {
                text: word.text.clone(),
                start: word.start,
                end: word.end,
            })
            .collect()
    } else {
        let units = stage_units(line);
        let count = units.len().max(1);
        let span = line.end.saturating_sub(line.at);
        units
            .into_iter()
            .enumerate()
            .map(|(index, text)| {
                let start = line.at + span.mul_f32(index as f32 / count as f32);
                let end = line.at + span.mul_f32((index + 1) as f32 / count as f32);
                StageWord { text, start, end }
            })
            .collect()
    };
    StageLine {
        at: line.at,
        end: line.end,
        words,
    }
}

/// Where the stage canvas is, how large and where playback is.
#[derive(Clone, Copy)]
struct StageArea {
    ox: f32,
    oy: f32,
    width: f32,
    height: f32,
    size: f32,
    position: Duration,
    fade: f32,
    sparks: bool,
    accent: Hsla,
    /// False when interface animations are off: words are painted in their
    /// resting pose instead of springing, glowing and drifting.
    motion: bool,
    tune: StageTune,
}

fn stage_layer(
    line: &Line,
    style: StageStyle,
    size: f32,
    position: Duration,
    fade: f32,
    sparks: bool,
    accent: Hsla,
    behind: bool,
    motion: bool,
    tune: StageTune,
) -> Div {
    let data = stage_line_data(line);
    let drawing = canvas(
        |_, _, _| {},
        move |area, _, window, cx| {
            let stage = StageArea {
                ox: f32::from(area.origin.x),
                oy: f32::from(area.origin.y),
                width: f32::from(area.size.width),
                height: f32::from(area.size.height),
                size,
                position,
                fade,
                sparks: sparks && motion,
                accent,
                motion,
                tune,
            };
            match style {
                StageStyle::Flow => paint_flow(&stage, &data, window, cx),
                StageStyle::Steps => paint_steps(&stage, &data, window, cx),
                StageStyle::Tilt => paint_tilt(&stage, &data, window, cx),
            }
        },
    )
    .absolute()
    .top(px(0.))
    .left(px(0.))
    .size_full();
    let holder = div().relative().child(drawing);
    if behind {
        holder
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .size_full()
    } else {
        holder.flex_1().min_h_0().w_full()
    }
}

/// A small number from 0 to 1, as `lineRandom` in `ui_stage.go` takes it.
fn line_random(seed: f64, offset: f64) -> f32 {
    let x = (seed + offset).sin() * 10000.0;
    (x - x.floor()) as f32
}

fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

fn lerp_f(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn ease_out_cubic(t: f32) -> f32 {
    let t = clamp01(t);
    1.0 - (1.0 - t).powi(3)
}

fn spring_step(t: f32) -> f32 {
    if t <= 0.0 {
        return 0.0;
    }
    let e = (-10.0 * t).exp();
    1.0 - e * ((10.0 * t).cos() + (10.0 * t).sin())
}

fn font_of(weight: FontWeight, italic: bool) -> Font {
    let stage = crate::fonts::stage();
    let mut font = Font::default();
    let _ = weight;
    font.weight = stage.font_weight();
    if !stage.family.is_empty() {
        font.family = stage.family;
    }
    if italic {
        font.style = FontStyle::Italic;
    }
    font
}

fn shape_text(
    text: &str,
    size: f32,
    weight: FontWeight,
    italic: bool,
    color: Hsla,
    window: &Window,
) -> Rc<ShapedLine> {
    // Shaping at the supersampled size is the stage's most expensive step,
    // and the same word is asked for on every frame (up to eleven times:
    // once for the body and eight glow offsets, plus cached layout probes).
    // Keep the shaped lines keyed by text, size, font and colour, quantising
    // the alpha to 64 steps so a fade still hits the cache on almost every
    // frame while looking continuous.
    let rgb = color.to_rgb();
    let key = (
        text.to_string(),
        size.to_bits(),
        format!("{weight:?}|{}|{}|{italic}", crate::fonts::stage().family, crate::fonts::stage().weight),
        (rgb.r.clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgb.g.clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgb.b.clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgb.a.clamp(0.0, 1.0) * 24.0).round() as u8,
    );
    if let Some(line) = STAGE_SHAPES.with(|cache| cache.borrow().get(&key).cloned()) {
        return line;
    }
    let run = TextRun {
        len: text.len(),
        font: font_of(weight, italic),
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = Rc::new(window.text_system().shape_line(
        text.to_string().into(),
        px(size),
        &[run],
        None,
    ));
    STAGE_SHAPES.with(|cache| {
        let mut cache = cache.borrow_mut();
        if cache.len() > 900 {
            cache.clear();
        }
        cache.insert(key, line.clone());
    });
    line
}

/// Rasterizing stage glyphs at a larger size and drawing them back down
    /// through the same transform keeps words crisp at their biggest, gliding
    /// poses instead of blurring when a word swells up on screen. One ratio is
    /// used for every pass so layout and glow agree.
    const STAGE_SUPERSAMPLE: f32 = 1.75;

    fn measure_text(text: &str, size: f32, weight: FontWeight, italic: bool, window: &Window) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        let stage_font = crate::fonts::stage();
        let key = (
            text.to_string(),
            size.to_bits(),
            format!("{weight:?}|{}|{}", stage_font.family, stage_font.weight),
            italic,
        );
        let cached = STAGE_MEASURE.with(|cache| cache.borrow().get(&key).copied());
        if let Some(width) = cached {
            return width;
        }
        let width = f32::from(
            shape_text(text, size, weight, italic, white(1.0), window)
                .width(),
        );
        STAGE_MEASURE.with(|cache| {
            let mut cache = cache.borrow_mut();
            // The stage draws a handful of lines: keep the cache small and
            // drop it whole rather than let old songs pile up in it.
            if cache.len() > 4096 {
                cache.clear();
            }
            cache.insert(key, width);
        });
        width
    }

    thread_local! {
        static STAGE_MEASURE: std::cell::RefCell<std::collections::HashMap<(String, u32, String, bool), f32>> =
            std::cell::RefCell::new(std::collections::HashMap::new());
        static STAGE_SHAPES: std::cell::RefCell<std::collections::HashMap<(String, u32, String, u8, u8, u8, u8), Rc<ShapedLine>>> =
            std::cell::RefCell::new(std::collections::HashMap::new());
    }

    /// Lets go of everything the stage made for itself — the measured word
    /// widths and every cached layer — as the listener leaves the stage or
    /// minimizes the window. They are made again when the stage shows.
    pub(crate) fn release_stage_resources() {
        STAGE_MEASURE.with(|cache| {
            let mut cache = cache.borrow_mut();
            if !cache.is_empty() {
                cache.clear();
                cache.shrink_to_fit();
            }
        });
        STAGE_SHAPES.with(|cache| {
            let mut cache = cache.borrow_mut();
            if !cache.is_empty() {
                cache.clear();
                cache.shrink_to_fit();
            }
        });
    }

fn scaled_point(x: f32, y: f32) -> Point<ScaledPixels> {
    Point {
        x: ScaledPixels(x),
        y: ScaledPixels(y),
    }
}

/// A transform that turns or scales about `origin` and puts it at `target`,
/// in the window's scaled pixels.
fn matrix_about(
    origin: (f32, f32),
    target: (f32, f32),
    rotate_deg: f32,
    scale: f32,
    sf: f32,
) -> TransformationMatrix {
    let angle = rotate_deg.to_radians();
    let (sin, cos) = (angle.sin(), angle.cos());
    let ox = origin.0 * sf;
    let oy = origin.1 * sf;
    let tx = target.0 * sf - (cos * scale * ox - sin * scale * oy);
    let ty = target.1 * sf - (sin * scale * ox + cos * scale * oy);
    TransformationMatrix {
        rotation_scale: [[cos * scale, -sin * scale], [sin * scale, cos * scale]],
        translation: [tx, ty],
    }
}

/// How long a word's sparks fly after it is sung, as `sparkTime` in
/// `ui_stage_styles.go` keeps it.
const SPARK_TIME: f32 = 0.6;

fn paint_shaped(
    line: &ShapedLine,
    x: f32,
    y: f32,
    line_height: f32,
    matrix: Option<TransformationMatrix>,
    window: &mut Window,
    cx: &mut App,
) {
    match matrix {
        Some(matrix) => {
            let _ = line.paint_transformed(
                point(px(x), px(y)),
                px(line_height),
                TextAlign::Left,
                None,
                matrix,
                window,
                cx,
            );
        }
        None => {
            let _ = line.paint(
                point(px(x), px(y)),
                px(line_height),
                TextAlign::Left,
                None,
                window,
                cx,
            );
        }
    }
}

/// Sparks thrown off a word as it lands, as `stageSparks` in
/// `ui_stage_styles.go` draws them.
#[allow(clippy::too_many_arguments)]
fn paint_sparks(
    center_x: f32,
    center_y: f32,
    word_w: f32,
    word_h: f32,
    since: f32,
    last: bool,
    seed: f64,
    accent: Hsla,
    window: &mut Window,
) {
    if since < 0.0 || since >= SPARK_TIME {
        return;
    }
    let t = since / SPARK_TIME;
    let rays = if last { 16 } else { 9 };
    let reach = word_w.max(word_h) * 0.75 * if last { 1.6 } else { 1.0 };
    let out = 1.0 - (1.0 - t).powi(3);
    let fade = (1.0 - t).powi(2);
    let color = lighten(accent, 0.6 * (1.0 - t)).opacity(0.9 * fade);
    let line_w = 0.8 + 1.6 * (1.0 - t);
    for ray in 0..rays {
        let angle = std::f32::consts::TAU
            * (ray as f32 + line_random(seed, ray as f64) * 0.7)
            / rays as f32;
        let (dx, dy) = (angle.cos(), angle.sin());
        let edge = word_w / 2.0 * 0.7 * dx.abs() + word_h / 2.0 * 0.7 * dy.abs();
        let head = edge + reach * (0.55 + 0.45 * line_random(seed, ray as f64 + 50.0)) * out;
        let tail = edge.max(head - reach * 0.3 * (1.0 - t));
        let mut path = PathBuilder::stroke(px(line_w));
        path.move_to(point(
            px(center_x + dx * tail),
            px(center_y + dy * tail),
        ));
        path.line_to(point(
            px(center_x + dx * head),
            px(center_y + dy * head),
        ));
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    }
}

/// Where a word of the stage sits and leans, as `wordShape` in
/// `ui_stage.go` has it.
#[derive(Clone, Copy)]
struct FlowShape {
    x: f32,
    y: f32,
    rotate: f32,
    scale: f32,
    drift: f32,
    margin: f32,
    last: bool,
}

fn space_words(shapes: &mut [FlowShape], widths: &[f32], gap: f32) {
    for i in 0..shapes.len() {
        let grow = widths[i] * (shapes[i].scale * 1.4 - 1.0) / 2.0;
        let mut next = 0.0;
        let mut toward = 0.0;
        if i + 1 < shapes.len() {
            next = widths[i + 1] * (shapes[i + 1].scale * 1.4 - 1.0) / 2.0;
            toward = shapes[i].x - shapes[i + 1].x;
        }
        shapes[i].margin = (2.0 * gap).max(grow + next + toward + gap);
    }
}

fn flow_shapes(line: &StageLine, f: f32, widths: &[f32]) -> Vec<FlowShape> {
    let seed = line.at.as_millis() as f64;
    let mut shapes: Vec<FlowShape> = (0..line.words.len())
        .map(|i| {
            let ws = seed + i as f64;
            FlowShape {
                x: (line_random(ws, 1.0) - 0.5) * 36.0,
                y: (line_random(ws, 2.0) - 0.5) * 36.0,
                rotate: (line_random(ws, 3.0) - 0.5) * 10.0,
                scale: 1.1 + line_random(ws, 4.0) * 0.2,
                drift: (line_random(ws, 5.0) - 0.5) * 10.0,
                margin: 0.0,
                last: false,
            }
        })
        .collect();
    space_words(&mut shapes, widths, f * 0.08);
    if let Some(last) = shapes.last_mut() {
        last.last = true;
    }
    shapes
}

struct WordPose {
    x: f32,
    y: f32,
    scale: f32,
    rotate: f32,
    opacity: f32,
    alpha: f32,
    glow: f32,
    since: f32,
}

/// How a word looks at `pos`, as `evalStageWord` in `ui_stage.go` works it
/// out: waiting small and off to a side, springing to its place and filling
/// with light as it is sung, then settling, dimming and drifting.
fn eval_word(word: &StageWord, shape: &FlowShape, pos: Duration, motion: bool) -> WordPose {
    if !motion {
        return WordPose {
            x: shape.x,
            y: shape.y,
            scale: shape.scale,
            rotate: shape.rotate,
            opacity: 1.0,
            alpha: 1.0,
            glow: 0.0,
            since: 1.0,
        };
    }
    let lookahead = Duration::from_millis(80);
    let start = word.start.saturating_sub(lookahead);
    let end = word.end.max(word.start + Duration::from_millis(150));
    let since = (pos.as_secs_f64() - start.as_secs_f64()) as f32;
    let after = (pos.as_secs_f64() - end.as_secs_f64()) as f32;
    let singing = (end.saturating_sub(word.start).as_secs_f32()).max(0.08);
    let mut x = shape.x + shape.y.sin() * 100.0;
    let mut y = shape.y + shape.x.cos() * 50.0;
    let mut scale = 0.5;
    let mut rotate = shape.rotate + 20.0;
    let mut opacity = 0.0;
    let mut alpha = 0.5;
    let mut glow = 0.0;
    if since > 0.0 {
        let e = spring_step(since);
        x = lerp_f(x, shape.x, e);
        y = lerp_f(y, shape.y, e);
        scale = lerp_f(0.5, shape.scale * 1.4, e);
        rotate = lerp_f(shape.rotate + 20.0, shape.rotate, e);
        opacity = clamp01(since / 0.1);
        alpha = lerp_f(0.5, 1.0, clamp01(since / singing));
        glow = clamp01(since / (0.3 * singing).max(0.08));
    }
    if after > 0.0 {
        let q = ease_out_cubic(after / 0.5);
        scale = lerp_f(shape.scale * 1.4, shape.scale, q);
        opacity = lerp_f(1.0, 0.82, q);
        rotate = shape.rotate + shape.drift * clamp01(after / 5.0);
        alpha = lerp_f(1.0, 0.5, ease_out_cubic(after / 0.8));
        glow = 1.0 - clamp01(after / 0.9);
    }
    WordPose {
        x,
        y,
        scale,
        rotate,
        opacity,
        alpha,
        glow,
        since,
    }
}

/// One line in the stage's Flow style, as `stageLine` and `stageWord` in
/// `ui_stage.go` draw it.
fn paint_flow(stage: &StageArea, line: &StageLine, window: &mut Window, cx: &mut App) {
    if line.words.is_empty() || stage.size <= 0.0 {
        return;
    }
    let f = stage.size;
    let weight = FontWeight::EXTRA_BOLD;
    let sf = window.scale_factor();
    let widths: Vec<f32> = line
        .words
        .iter()
        .map(|word| measure_text(&word.text, f, weight, false, window))
        .collect();
    let shapes = flow_shapes(line, f, &widths);
    let avail = stage.width * 0.8;
    let pad = stage.width * 0.1;
    let spacing_px = f * 0.30 * stage.tune.spacing.max(0.0);
    let mut rows: Vec<Vec<usize>> = Vec::new();
    let mut row: Vec<usize> = Vec::new();
    let mut row_width = 0.0f32;
    for i in 0..line.words.len() {
        let item = widths[i] + shapes[i].margin + spacing_px;
        if !row.is_empty() && row_width + item > avail && row_width > 0.0 {
            rows.push(std::mem::take(&mut row));
            row_width = 0.0;
        }
        row.push(i);
        row_width += item;
    }
    if !row.is_empty() {
        rows.push(row);
    }
    let row_h = f * 1.2;
    let total_h = rows.len() as f32 * row_h;
    let seed = line.at.as_millis() as i64;
    let (justify, lift) = if stage.tune.legacy_layout {
        // Classic "Legacy Layout": centred, vertically stable rows.
        (1, 0.0)
    } else {
        (
            ((seed % 3) + 3) % 3,
            [-0.14f32, 0.0, 0.12][(((seed * 2) % 3 + 3) % 3) as usize],
        )
    };
    let wm = stage.tune.word_motion.clamp(0.0, 2.0);
    let start_y = stage.oy + (stage.height - total_h) / 2.0 + lift * stage.height;
    for (ri, indices) in rows.iter().enumerate() {
        let row_w: f32 = indices
            .iter()
            .map(|&i| widths[i] + shapes[i].margin + spacing_px)
            .sum();
        let row_x = match justify {
            0 => stage.ox + pad,
            1 => stage.ox + (stage.width - row_w) / 2.0,
            _ => stage.ox + stage.width - pad - row_w,
        };
        let top = start_y + ri as f32 * row_h;
        let mut cursor = row_x;
        for &i in indices {
            let word = &line.words[i];
            let shape = &shapes[i];
            let bx = cursor;
            cursor += widths[i] + shape.margin + spacing_px;
            let mut pose = eval_word(word, shape, stage.position, stage.motion);
            let t_sec = stage.position.as_secs_f32();
            if stage.motion {
                // Breathing float (Classic / Folia `breathingFloatMultiplier`).
                pose.y *= stage.tune.float_amp * wm;
                pose.y += (t_sec * 1.25 + i as f32 * 1.7).sin() * f * 0.028 * stage.tune.float_amp * wm;
                pose.rotate *= wm;
                if stage.tune.handwriting {
                    // Handwriting feel: light pen-like tilt/offset per word.
                    pose.rotate += (i as f32 * 1.9 + t_sec * 0.7).sin() * 3.2 * wm;
                    pose.y += (i as f32 * 2.3 + t_sec * 1.1).cos() * f * 0.018 * wm;
                }
            } else {
                pose.y *= stage.tune.float_amp.min(1.0) * (0.35 + 0.65 * wm.min(1.0));
            }
            if !stage.tune.word_rotation {
                pose.rotate = 0.0;
            }
            let opacity = pose.opacity * stage.fade;
            let w = widths[i];
            let center_x = bx + w / 2.0;
            let center_y = top + row_h / 2.0;
            let keyword = stage.tune.keyword_colors
                && !all_marks(&word.text)
                && (indices.first().copied() == Some(i) || i % 5 == 2);
            let bloom = stage.tune.text_bloom.clamp(0.0, 2.0);
            if opacity > 0.002 {
                let q = STAGE_SUPERSAMPLE;
                // The word again in the accent, blurred around it as its glow.
                let glow_alpha = (0.50 * pose.glow * opacity * bloom).clamp(0.0, 1.0);
                if pose.glow > 0.01 && glow_alpha > 0.002 {
                    let glow_color = stage.accent.opacity(glow_alpha);
                    let glow_line = shape_text(&word.text, f * q, weight, false, glow_color, window);
                    let matrix = matrix_about(
                        (center_x, center_y),
                        (center_x + pose.x, center_y + pose.y),
                        pose.rotate,
                        pose.scale / q,
                        sf,
                    );
                    let radius = f * 0.09 * (0.55 + 0.45 * bloom);
                    for (dx, dy) in [
                        (-radius, 0.0),
                        (-radius * 0.707, -radius * 0.707),
                        (0.0, -radius),
                        (radius * 0.707, -radius * 0.707),
                        (radius, 0.0),
                        (radius * 0.707, radius * 0.707),
                        (0.0, radius),
                        (-radius * 0.707, radius * 0.707),
                    ] {
                        let halo = TransformationMatrix::unit()
                            .translate(scaled_point(dx * sf, dy * sf))
                            .compose(matrix);
                        // A finer ring has twice the samples; each one is
                        // lighter so the bloom keeps its strength.
                        paint_shaped(
                            &glow_line,
                            bx - w * (q - 1.0) / 2.0,
                            top - row_h * (q - 1.0) / 2.0,
                            row_h * q,
                            Some(halo),
                            window,
                            cx,
                        );
                    }
                }
                let alpha = (pose.alpha * opacity).clamp(0.0, 1.0);
                let body_col = if keyword {
                    Hsla { h: stage.accent.h, s: 0.58, l: 0.80, a: alpha }
                } else {
                    white(alpha)
                };
                let body = shape_text(&word.text, f * q, weight, false, body_col, window);
                let matrix = matrix_about(
                    (center_x, center_y),
                    (center_x + pose.x, center_y + pose.y),
                    pose.rotate,
                    pose.scale / q,
                    sf,
                );
                paint_shaped(
                    &body,
                    bx - w * (q - 1.0) / 2.0,
                    top - row_h * (q - 1.0) / 2.0,
                    row_h * q,
                    Some(matrix),
                    window,
                    cx,
                );
            }
            if stage.sparks {
                paint_sparks(
                    center_x + pose.x,
                    center_y + pose.y,
                    w * pose.scale,
                    row_h * pose.scale,
                    pose.since,
                    shape.last,
                    word.start.as_millis() as f64,
                    stage.accent,
                    window,
                );
            }
        }
    }
}

/// Whether a character breaks a line on the stage: a space or punctuation.
fn is_mark(c: char) -> bool {
    c.is_whitespace()
        || c.is_ascii_punctuation()
        || matches!(
            c,
            '，' | '。'
                | '！'
                | '？'
                | '：'
                | '；'
                | '、'
                | '…'
                | '—'
                | '“'
                | '”'
                | '‘'
                | '’'
                | '（'
                | '）'
                | '《'
                | '》'
                | '·'
                | '「'
                | '」'
                | '『'
                | '』'
                | '〜'
                | '～'
                | '．'
        )
}

fn all_marks(text: &str) -> bool {
    !text.is_empty() && text.chars().all(is_mark)
}

/// The units a line breaks between on Steps and Tilt, as `stageUnits` in
/// `ui_stage_styles.go` splits it, as spans of words.
fn stage_unit_spans(words: &[StageWord]) -> Vec<(usize, usize)> {
    let mut units: Vec<(usize, usize)> = Vec::new();
    let mut from = 0usize;
    let mut push_phrase = |units: &mut Vec<(usize, usize)>, from: usize, to: usize| {
        let len = to - from;
        let mut n = (len + 3) / 4;
        if len <= 6 {
            n = 1;
        }
        for k in 0..n {
            units.push((
                from + len * k / n,
                from + len * (k + 1) / n,
            ));
        }
    };
    for (i, word) in words.iter().enumerate() {
        if i == from && !units.is_empty() && all_marks(&word.text) {
            if let Some(last) = units.last_mut() {
                last.1 = i + 1;
            }
            from = i + 1;
            continue;
        }
        let last = word.text.chars().last();
        let closes = i + 1 == words.len()
            || last.is_some_and(|c| is_mark(c) && !matches!(c, '\'' | '’' | '-'));
        if closes {
            push_phrase(&mut units, from, i + 1);
            from = i + 1;
        }
    }
    units
}

fn words_chars(words: &[StageWord]) -> usize {
    words
        .iter()
        .map(|word| word.text.trim().chars().count())
        .sum()
}

struct PartitaRow {
    from: usize,
    to: usize,
    x: f32,
    y: f32,
    scale: f32,
    left: bool,
}

/// A line broken into uneven staggered rows, as `partitaRows` in
/// `ui_stage_styles.go` breaks it.
fn partita_rows(
    line: &StageLine,
    units: &[(usize, usize)],
    h: f32,
    stagger_min: f32,
    stagger_max: f32,
    row_limit: usize,
) -> Vec<PartitaRow> {
    if units.is_empty() {
        return Vec::new();
    }
    let seed = line.at.as_millis() as f64 / 1000.0;
    let mut k = 0.0f64;
    let mut random = || {
        k += 1.0;
        line_random(seed, k)
    };
    let auto_rows = ((h * 0.65 / 100.0) as usize).max(1);
    let cap = if row_limit > 0 { row_limit.clamp(1, 16) } else { auto_rows };
    let count = units.len().min(cap).max(1);
    let mut rows = Vec::with_capacity(count);
    let mut left_count = units.len();
    let mut unit = 0usize;
    for i in 0..count {
        let mut n = left_count;
        if i < count - 1 {
            let avg = left_count as f32 / (count - i) as f32;
            let jitter = avg + (random() - 0.5) * avg;
            let upper = (avg * 1.5).ceil() as usize;
            n = upper.min((jitter.round() as usize).max(1));
        }
        n = n.max(1).min(left_count - (count - i - 1));
        let span = (stagger_max - stagger_min).max(0.0);
        let stagger = stagger_min + random() * span;
        let scale = 0.8 + random() * 0.9;
        let left = i % 2 == 0;
        rows.push(PartitaRow {
            from: units[unit].0,
            to: units[unit + n - 1].1,
            x: if left { -stagger } else { stagger },
            y: (i as f32 - (count - 1) as f32 / 2.0) * 2.5,
            scale,
            left,
        });
        unit += n;
        left_count -= n;
    }
    rows
}

/// One line in the stage's Steps style, 云阶, as `partitaLine` in
/// `ui_stage_styles.go` draws it: staggered rows sliding in from their
/// guides, their words springing in as they are sung.
fn paint_steps(stage: &StageArea, line: &StageLine, window: &mut Window, cx: &mut App) {
    if line.words.is_empty() || stage.size <= 0.0 {
        return;
    }
    let sf = window.scale_factor();
    let units = if stage.tune.semantic_layout {
        stage_unit_spans(&line.words)
    } else {
        (0..line.words.len()).map(|i| (i, i + 1)).collect()
    };
    let rows = partita_rows(
        line,
        &units,
        stage.height,
        stage.tune.stagger_min,
        stage.tune.stagger_max,
        stage.tune.row_limit,
    );
    if rows.is_empty() {
        return;
    }
    let wm = stage.tune.word_motion.clamp(0.0, 2.0);
    let t_sec = stage.position.as_secs_f32();
    let weight = FontWeight::EXTRA_BOLD;
    let mut f = stage.size * 0.8;
    if words_chars(&line.words) > 40 {
        f *= 0.8;
    }
    let text_h = f * 1.2;
    let row_h = text_h + 6.0;
    let count = rows.len();
    let total_h = count as f32 * row_h;
    let stack_top = stage.oy + (stage.height - total_h) / 2.0;
    let center = (stage.ox + stage.width / 2.0, stage.oy + stage.height / 2.0);
    let grow = 1.0 + 0.05 * (1.0 - stage.fade);
    let lookahead = Duration::from_millis(80);
    for (ri, row) in rows.iter().enumerate() {
        let words = &line.words[row.from..row.to];
        if words.is_empty() {
            continue;
        }
        let seed = words[0].start.as_millis() as f64 / 1000.0;
        let widths: Vec<f32> = words
            .iter()
            .map(|word| measure_text(&word.text, f, weight, false, window))
            .collect();
        let mut shapes: Vec<FlowShape> = (0..words.len())
            .map(|i| {
                let ws = seed + i as f64 * 7.13;
                FlowShape {
                    x: (line_random(ws, 1.0) - 0.5) * 12.0,
                    y: (line_random(ws, 2.0) - 0.5) * 12.0,
                    rotate: (line_random(ws, 3.0) - 0.5) * 6.0,
                    scale: row.scale,
                    drift: (line_random(ws, 8.0) - 0.5) * 20.0,
                    margin: 0.0,
                    last: false,
                }
            })
            .collect();
        space_words(
            &mut shapes,
            &widths,
            f * (0.1 + 0.16 * stage.tune.spacing.clamp(0.0, 2.0)),
        );
        if let Some(last) = shapes.last_mut() {
            last.margin = 0.0;
            last.last = ri == count - 1;
        }
        let inner_w: f32 = widths
            .iter()
            .zip(shapes.iter())
            .map(|(w, s)| w + s.margin)
            .sum();
        let row_w = inner_w + 16.0;
        let first = &words[0];
        let last_word = &words[words.len() - 1];
        let since = (stage.position.as_secs_f64()
            - first.start.saturating_sub(lookahead).as_secs_f64()) as f32;
        let end_at = last_word
            .end
            .max(last_word.start + Duration::from_millis(150));
        let end = (stage.position.as_secs_f64() - end_at.as_secs_f64()) as f32;
        let side = if row.left { -40.0 } else { 40.0 };
        let mut vx = row.x + side;
        let mut vscale = 0.85f32;
        let mut vopacity = 0.0f32;
        if since > 0.0 {
            let e = spring_step(since);
            vx = lerp_f(row.x + side, row.x, e);
            vscale = lerp_f(0.85, 1.0, e);
            vopacity = clamp01(since / 0.1);
        }
        let guide = ease_out_cubic(since / 0.4);
        let (guide_color, guide_alpha) = if end > 0.0 {
            (white(1.0), 0.22)
        } else if since > 0.0 {
            (stage.accent, 1.0)
        } else {
            (white(1.0), 0.14)
        };
        let row_y0 = stack_top + ri as f32 * row_h + row_h / 2.0 + row.y;
        // Container grow about the stage's centre, then the row's own
        // translation and scale about its resting box.
        let r0 = (stage.ox + stage.width / 2.0, stack_top + ri as f32 * row_h + row_h / 2.0);
        let container = matrix_about(center, center, 0.0, grow, sf);
        let row_matrix = matrix_about(
            r0,
            (r0.0 + vx, r0.1 + row.y),
            0.0,
            vscale,
            sf,
        );
        let row_total = container.compose(row_matrix);
        // Where the row box ends up on screen, for its guide.
        let row_world_x = center.0 + grow * ((r0.0 + vx) - center.0);
        let row_world_y = center.1 + grow * ((row_y0) - center.1);
        let scale_world = vscale * grow;
        let half_w = row_w * scale_world / 2.0;
        let left_edge = row_world_x - half_w;
        let right_edge = row_world_x + half_w;
        let bottom = row_world_y + row_h * scale_world / 2.0;
        if stage.tune.guide_lines && guide > 0.0 {
            let color = guide_color.opacity((guide_alpha * guide).clamp(0.0, 1.0));
            if row.left {
                stroke_line(window, left_edge - 8.0, bottom + 16.0, left_edge - 8.0, bottom + 16.0 - 32.0 * guide, 1.0, color);
                stroke_line(window, left_edge - 16.0, bottom + 8.0, left_edge - 16.0 + (row_w + 36.0) * guide, bottom + 8.0, 1.0, color);
            } else {
                stroke_line(window, right_edge + 8.0, bottom + 16.0, right_edge + 8.0, bottom + 16.0 - 32.0 * guide, 1.0, color);
                stroke_line(window, right_edge + 16.0, bottom + 8.0, right_edge + 16.0 - (row_w + 36.0) * guide, bottom + 8.0, 1.0, color);
            }
        }
        let row_opacity = vopacity * stage.fade;
        let mut cursor = 0.0f32;
        let row_cx = r0.0;
        let row_cy = r0.1;
        for (wi, word) in words.iter().enumerate() {
            let shape = &shapes[wi];
            let w = widths[wi];
            let base_left = row_cx - row_w / 2.0 + 8.0 + cursor;
            cursor += w + shape.margin;
            let c0 = (base_left + w / 2.0, row_cy);
            let mut pose = eval_word(word, shape, stage.position, stage.motion);
            if stage.motion {
                pose.x *= wm;
                pose.y *= wm * stage.tune.float_amp;
                pose.y += (t_sec * 1.25 + wi as f32 * 1.7).sin() * f * 0.025 * stage.tune.float_amp;
                pose.rotate *= wm;
                if stage.tune.handwriting {
                    pose.rotate += (wi as f32 * 1.9 + t_sec * 0.7).sin() * 3.2 * wm;
                    pose.y += (wi as f32 * 2.3 + t_sec * 1.1).cos() * f * 0.016 * wm;
                }
            } else {
                pose.y *= stage.tune.float_amp.min(1.0) * (0.35 + 0.65 * wm.min(1.0));
            }
            if !stage.tune.word_rotation {
                pose.rotate = 0.0;
            }
            if stage.tune.whole_line {
                pose.opacity = 1.0;
                pose.alpha = pose.alpha.max(1.0);
            }
            // Tempera glyph settle stretch: characters land slightly tall and
            // settle into their box as the spring resolves.
            if stage.tune.stretch > 0.001 {
                let settle = (1.0 - pose.opacity.clamp(0.0, 1.0)) * stage.tune.stretch;
                pose.scale *= 1.0 + 0.07 * settle;
            }
            let opacity = pose.opacity * row_opacity;
            if opacity <= 0.002 {
                continue;
            }
            let keyword = stage.tune.keyword_colors
                && !all_marks(&word.text)
                && (wi == 0 || wi % 5 == 3);
            let body_alpha = (pose.alpha * opacity).clamp(0.0, 1.0);
            let body_col = if stage.tune.text_invert {
                Hsla { h: stage.accent.h, s: 0.40, l: 0.10, a: body_alpha }
            } else if keyword {
                Hsla { h: stage.accent.h, s: 0.58, l: 0.80, a: body_alpha }
            } else {
                white(body_alpha)
            };
            let q = STAGE_SUPERSAMPLE;
            let word_matrix = matrix_about(
                c0,
                (c0.0 + pose.x, c0.1 + pose.y),
                pose.rotate,
                pose.scale / q,
                sf,
            );
            let matrix = row_total.compose(word_matrix);
            let hq_x = c0.0 - w * q / 2.0;
            let hq_y = row_cy - text_h * q / 2.0;
            if pose.glow > 0.01 || stage.tune.text_invert {
                let boost = if stage.tune.text_invert { 1.6 } else { 1.0 };
                let g_amt = if stage.tune.text_invert { pose.glow.max(0.45) * 0.8 } else { 0.50 * pose.glow };
                let glow_color = stage
                    .accent
                    .opacity((g_amt * boost * opacity).clamp(0.0, 1.0));
                let glow_line = shape_text(&word.text, f * q, weight, false, glow_color, window);
                let radius = f * 0.09 * if stage.tune.text_invert { 1.25 } else { 1.0 };
                for (dx, dy) in [
                    (-radius, 0.0),
                    (-radius * 0.707, -radius * 0.707),
                    (0.0, -radius),
                    (radius * 0.707, -radius * 0.707),
                    (radius, 0.0),
                    (radius * 0.707, radius * 0.707),
                    (0.0, radius),
                    (-radius * 0.707, radius * 0.707),
                ] {
                    let halo = TransformationMatrix::unit()
                        .translate(scaled_point(dx * sf, dy * sf))
                        .compose(matrix);
                    paint_shaped(
                        &glow_line,
                        hq_x,
                        hq_y,
                        text_h * q,
                        Some(halo),
                        window,
                        cx,
                    );
                }
            }
            let body = shape_text(
                &word.text,
                f * q,
                weight,
                false,
                body_col,
                window,
            );
            if stage.tune.text_invert {
                // Inverted (ink) lyrics sit on a bright accent underlay.
                let back = shape_text(
                    &word.text,
                    f * q,
                    weight,
                    false,
                    stage.accent.opacity((0.88 * body_alpha).clamp(0.0, 1.0)),
                    window,
                );
                paint_shaped(&back, hq_x, hq_y, text_h * q, Some(matrix), window, cx);
            }
            paint_shaped(
                &body,
                hq_x,
                hq_y,
                text_h * q,
                Some(matrix),
                window,
                cx,
            );
            if stage.sparks {
                let world_x = center.0 + grow * ((c0.0 + pose.x) - center.0);
                let world_y = center.1 + grow * ((c0.1 + pose.y) - center.1);
                paint_sparks(
                    world_x,
                    world_y,
                    w * pose.scale * scale_world,
                    text_h * pose.scale * scale_world,
                    pose.since,
                    shape.last,
                    word.start.as_millis() as f64,
                    stage.accent,
                    window,
                );
            }
        }
    }
}

#[derive(Clone, Copy)]
struct TiltPart {
    from: usize,
    to: usize,
    lean: bool,
    tail: bool,
}

/// A line broken into parts for Tilt, as `tiltParts` in
/// `ui_stage_styles.go` breaks it.
fn tilt_parts(
    line: &StageLine,
    units: &[(usize, usize)],
    split_prob: f32,
    tilt_prob: f32,
    fits: &mut dyn FnMut(&[TiltPart]) -> bool,
) -> Vec<TiltPart> {
    if units.is_empty() {
        return Vec::new();
    }
    let seed = line.at.as_millis() as f64 / 1000.0;
    let chars = words_chars(&line.words) as f32;
    let score = ((chars as f64 + 4.0).ln() / 24f64.ln())
        * (line_random(seed, 1.0) as f64 * 0.6 + 0.7)
        * 0.75
        * ((split_prob / 0.75) as f64).clamp(0.05, 4.0);
    let mut n = 4usize;
    for (i, at) in [0.45f64, 1.05, 1.7].iter().enumerate() {
        if score < *at {
            n = i + 1;
            break;
        }
    }
    let mut parts: Vec<TiltPart>;
    loop {
        parts = split_parts(&line.words, units, n.min(units.len()));
        let mut lean: Vec<usize> = Vec::new();
        for i in 0..parts.len() {
            if line_random(seed, 100.0 + i as f64) < tilt_prob {
                lean.push(i);
            }
        }
        if !lean.is_empty() {
            let pick = (line_random(seed, 200.0) * lean.len() as f32) as usize;
            let pick = pick.min(lean.len() - 1);
            parts[lean[pick]].lean = true;
        }
        if n >= 4 || n >= units.len() || fits(&parts) {
            break;
        }
        n += 1;
    }
    let k = parts.len();
    if k > 1 && !parts[k - 1].lean {
        let last = words_chars(&line.words[parts[k - 1].from..parts[k - 1].to]);
        let before = words_chars(&line.words[parts[k - 2].from..parts[k - 2].to]);
        parts[k - 1].tail = last <= 2 && last * 2 <= before;
    }
    parts
}

fn split_parts(words: &[StageWord], units: &[(usize, usize)], n: usize) -> Vec<TiltPart> {
    let total = words_chars(words) as f32;
    let mut before = vec![0.0f32; units.len() + 1];
    for (i, unit) in units.iter().enumerate() {
        before[i + 1] = before[i] + words_chars(&words[unit.0..unit.1]) as f32;
    }
    let mut parts = Vec::with_capacity(n);
    let mut from = 0usize;
    for k in 1..n {
        let mut at: Option<usize> = None;
        let mut best = 0.0f32;
        for cut in (from + 1)..=(units.len() - (n - k)) {
            let mut d = (before[cut] - total * k as f32 / n as f32).abs();
            if let Some(last_char) = words[units[cut - 1].1 - 1]
                .text
                .trim()
                .chars()
                .last()
            {
                if is_mark(last_char) && !last_char.is_whitespace() {
                    d -= total * 0.15;
                }
            }
            if at.is_none() || d < best {
                at = Some(cut);
                best = d;
            }
        }
        let cut = at.unwrap_or(from + 1);
        parts.push(TiltPart {
            from: units[from].0,
            to: units[cut - 1].1,
            lean: false,
            tail: false,
        });
        from = cut;
    }
    parts.push(TiltPart {
        from: units[from].0,
        to: units[units.len() - 1].1,
        lean: false,
        tail: false,
    });
    parts
}

const TILT_LEAD: Duration = Duration::from_millis(250);

fn tilt_weight_spacing(part: &TiltPart) -> (FontWeight, f32) {
    if part.lean {
        (FontWeight::LIGHT, 0.15)
    } else {
        (FontWeight::NORMAL, 0.08)
    }
}

fn tilt_text(line: &StageLine, part: &TiltPart) -> String {
    line.words[part.from..part.to]
        .iter()
        .map(|word| word.text.as_str())
        .collect::<String>()
        .trim()
        .to_string()
}

fn tilt_part_width(
    line: &StageLine,
    part: &TiltPart,
    size: f32,
    extra_spacing: f32,
    window: &Window,
) -> f32 {
    let (weight, spacing) = tilt_weight_spacing(part);
    let text = tilt_text(line, part);
    let base = measure_text(&text, size, weight, part.lean, window);
    base + text.chars().count() as f32 * size * (spacing + extra_spacing)
}

/// One line in the stage's Tilt style, 倾诉, as `tiltLine` and
/// `tiltPartView` in `ui_stage_styles.go` draw it: a few large parts, one
/// leaning in the accent, their characters fading and swelling in turn.
fn paint_tilt(stage: &StageArea, line: &StageLine, window: &mut Window, cx: &mut App) {
    if line.words.is_empty() || stage.width <= 0.0 {
        return;
    }
    let sf = window.scale_factor();
    let units = stage_unit_spans(&line.words);
    if units.is_empty() {
        return;
    }
    let extra_sp = 0.10 * stage.tune.spacing.max(0.0);
    let wm = stage.tune.word_motion.clamp(0.0, 2.0);
    let t_sec = stage.position.as_secs_f32();
    let mut size = (stage.width * 0.06875).min(90.0);
    let avail = stage.width * 0.85;
    let widest = |parts: &[TiltPart], size: f32, window: &Window| -> f32 {
        parts
            .iter()
            .map(|part| tilt_part_width(line, part, size, extra_sp, window))
            .fold(0.0f32, f32::max)
    };
    let parts = tilt_parts(line, &units, stage.tune.split_prob, stage.tune.tilt_prob, &mut |parts| {
        widest(parts, size, window) <= avail
    });
    if parts.is_empty() {
        return;
    }
    let widest_now = widest(&parts, size, window);
    if widest_now > avail {
        size *= (avail / widest_now).max(0.5);
    }
    let line_dy = -12.0 * (1.0 - stage.fade);
    let center_x = stage.ox + stage.width / 2.0;
    let center_y = stage.oy + stage.height / 2.0;
    let gap = 14.0f32;
    struct PartLayout {
        part: TiltPart,
        row_h: f32,
        size: f32,
        center_y: f32,
    }
    let mut layouts: Vec<PartLayout> = Vec::new();
    let mut total_h = 0.0f32;
    for part in &parts {
        let mut part_size = size;
        if part.tail {
            part_size *= 1.18;
        }
        let line_height = if part.lean { 1.25 } else { 1.35 };
        let row_h = part_size * line_height;
        layouts.push(PartLayout {
            part: *part,
            row_h,
            size: part_size,
            center_y: 0.0,
        });
        total_h += row_h;
    }
    total_h += gap * (layouts.len().saturating_sub(1)) as f32;
    let mut cursor_y = center_y - total_h / 2.0;
    for layout in layouts.iter_mut() {
        layout.center_y = cursor_y + layout.row_h / 2.0;
        cursor_y += layout.row_h + gap;
    }
    let ease2 = |t: f32| -> f32 {
        let t = clamp01(t);
        1.0 - (1.0 - t) * (1.0 - t)
    };
    for (li, layout) in layouts.iter().enumerate() {
        let part = layout.part;
        let words = &line.words[part.from..part.to];
        if words.is_empty() {
            continue;
        }
        let weight = if part.lean {
            FontWeight::LIGHT
        } else {
            FontWeight::NORMAL
        };
        let size = layout.size;
        let (spacing, gap_w, pulse, stagger) = if part.lean {
            (0.15f32, 0.35f32, 0.18f32, 0.05f32)
        } else {
            (0.08f32, 0.25f32, 0.15f32, 0.04f32)
        };
        let spacing = spacing + extra_sp;
        let since = (stage.position.as_secs_f64()
            - words[0]
                .start
                .saturating_sub(TILT_LEAD)
                .as_secs_f64()) as f32;
        let in_amount = if part.lean {
            ease2(since / 0.6)
        } else {
            ease2(since / 0.55)
        };
        let row_opacity = (in_amount * stage.fade).clamp(0.0, 1.0);
        if row_opacity <= 0.002 {
            continue;
        }
        let foc = if part.lean { stage.tune.focus_scale } else { 1.0 };
        let row_scale = (if part.lean { 0.92 + 0.08 * in_amount } else { 1.0 }) * foc;
        let mut row_dy = if part.lean {
            24.0 * (1.0 - in_amount)
        } else {
            20.0 * (1.0 - in_amount)
        };
        row_dy *= wm * stage.tune.float_amp.max(0.0);
        if stage.motion {
            row_dy += (t_sec * 1.25 + li as f32 * 1.7).sin() * size * 0.028 * stage.tune.float_amp;
        } else {
            row_dy *= 0.35 + 0.65 * wm.min(1.0);
        }
        let row_cy = layout.center_y;
        let row_h = layout.row_h;
        let text_top = row_cy - row_h / 2.0;
        // Characters of the part, one cell each, spaces as gaps.
        struct Cell {
            ch: char,
            word: usize,
            start: Duration,
            each: Duration,
            char_k: usize,
            first_of_word: bool,
            last_of_word: bool,
        }
        let mut cells: Vec<Cell> = Vec::new();
        let mut k = 0usize;
        let mut cursor = 0.0f32;
        let mut pieces: Vec<(f32, Option<Cell>)> = Vec::new();
        for (wi, word) in words.iter().enumerate() {
            let text = word.text.trim_end().to_string();
            let n = text.chars().count().max(1);
            let each = word.end.saturating_sub(word.start) / n as u32;
            let mut i = 0usize;
            for ch in text.chars() {
                if ch.is_whitespace() {
                    pieces.push((size * gap_w, None));
                    cursor += size * gap_w;
                    i += 1;
                    continue;
                }
                let start = word.start + each * i as u32;
                let cell = Cell {
                    ch,
                    word: wi,
                    start,
                    each,
                    char_k: k,
                    first_of_word: i == 0,
                    last_of_word: wi + 1 == words.len() && i + 1 == n,
                };
                cells.push(Cell {
                    ch,
                    word: wi,
                    start,
                    each,
                    char_k: k,
                    first_of_word: i == 0,
                    last_of_word: wi + 1 == words.len() && i + 1 == n,
                });
                let w = measure_text(&ch.to_string(), size, weight, part.lean, window);
                pieces.push((w, Some(cell)));
                cursor += w + size * spacing;
                i += 1;
                k += 1;
            }
            if text != word.text && wi + 1 < words.len() {
                pieces.push((size * gap_w, None));
                cursor += size * gap_w;
            }
        }
        let row_w = cursor;
        let mut x = center_x - row_w / 2.0;
        for (w, cell) in pieces {
            let Some(cell) = cell else {
                x += w;
                continue;
            };
            let c0 = (x + w / 2.0, row_cy);
            let since_char = since - cell.char_k as f32 * stagger;
            let shown = ease2(since_char / 0.5);
            let alpha = (shown * row_opacity).clamp(0.0, 1.0);
            let start_secs = cell.start.as_secs_f64();
            let pos_secs = stage.position.as_secs_f64();
            let each_secs = cell.each.as_secs_f32();
            let d = each_secs.clamp(0.2, 0.9);
            let t = (pos_secs - start_secs) as f32;
            let swell = if t < 0.0 {
                0.0
            } else if t <= d {
                (t / d * std::f32::consts::PI).sin()
            } else {
                0.25 * clamp01((t - d) / (d * 1.2))
            };
            let char_scale = 1.0 + swell * pulse;
            let mut char_y = if part.lean {
                let base = size / 6.0 * (2.0 - shown);
                if cell.char_k % 2 == 0 {
                    -base
                } else {
                    base
                }
            } else {
                0.0
            };
            let mut char_angle = 0.0f32;
            if stage.tune.handwriting && stage.tune.word_rotation && stage.motion {
                char_angle = (cell.char_k as f32 * 0.45 + t_sec * 0.8 + li as f32).sin() * 2.6 * wm;
                char_y += (cell.char_k as f32 * 0.9 + t_sec * 1.2).cos() * size * 0.018 * wm;
            }
            if alpha > 0.002 {
                let color = match stage.tune.color_scheme {
                    1 => {
                        // Swap: leaning part white, body in the accent.
                        if part.lean { white(alpha) } else { stage.accent.opacity(alpha) }
                    }
                    2 => stage.accent.opacity(alpha),
                    3 => {
                        // Primary All: complementary tint for every part.
                        Hsla {
                            h: (stage.accent.h + 0.5).rem_euclid(1.0),
                            s: 0.36,
                            l: 0.84,
                            a: alpha,
                        }
                    }
                    _ => {
                        if part.lean {
                            stage.accent.opacity(alpha)
                        } else {
                            white(alpha)
                        }
                    }
                };
                let q = STAGE_SUPERSAMPLE;
                let ch_line = shape_text(&cell.ch.to_string(), size * q, weight, part.lean, color, window);
                let line_matrix = matrix_about(
                    (center_x, row_cy),
                    (center_x, row_cy + line_dy),
                    0.0,
                    1.0,
                    sf,
                );
                let row_matrix = matrix_about(
                    (center_x, row_cy),
                    (center_x, row_cy + row_dy),
                    0.0,
                    row_scale,
                    sf,
                );
                let char_matrix = matrix_about(
                    c0,
                    (c0.0, c0.1 + char_y),
                    char_angle,
                    char_scale / q,
                    sf,
                );
                let matrix = line_matrix.compose(row_matrix).compose(char_matrix);
                let origin_x = c0.0 - w * q / 2.0;
                let origin_y = row_cy - row_h * q / 2.0;
                paint_shaped(&ch_line, origin_x, origin_y, row_h * q, Some(matrix), window, cx);
            }
            if stage.sparks && cell.first_of_word {
                let word = &words[cell.word];
                let since_spark =
                    (pos_secs - word.start.as_secs_f64()) as f32;
                let world_x = center_x + row_scale * (c0.0 - center_x);
                let world_y = row_cy + row_dy + line_dy;
                paint_sparks(
                    world_x,
                    world_y,
                    w * row_scale,
                    row_h * row_scale,
                    since_spark,
                    cell.last_of_word,
                    word.start.as_millis() as f64,
                    stage.accent,
                    window,
                );
            }
            x += w + size * spacing;
        }
    }
}

/// Three dots breathing through a break, filling as the next line nears, as
/// `interlude` in `ui_stage.go` draws them.
fn interlude(position: Duration, from: Duration, to: Duration) -> Div {
    let span = to.saturating_sub(from).as_secs_f32().max(0.1);
    let progress = (position.saturating_sub(from).as_secs_f32() / span).clamp(0., 1.);
    let breath = 1.0 + 0.12 * (position.as_secs_f32() / 0.42).sin();
    let drawing = canvas(
        |_, _, _| {},
        move |area, _, window, _| {
            let cx = f32::from(area.origin.x) + f32::from(area.size.width) / 2.0;
            let cy = f32::from(area.origin.y) + f32::from(area.size.height) / 2.0;
            for index in 0..3 {
                let lit = (progress * 3.0 - index as f32).clamp(0.0, 1.0);
                crate::now_playing::fill_circle(
                    window,
                    cx + (index as f32 - 1.0) * 34.0,
                    cy,
                    8.0 * breath,
                    white(0.2 + 0.7 * lit),
                );
            }
        },
    )
    .absolute()
    .top(px(0.))
    .left(px(0.))
    .size_full();
    div()
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .child(drawing)
}

/// The slim bar along the foot of the stage: what plays, where it is, and the
/// controls.
fn stage_bar(
    view: &AppView,
    snapshot: &Snapshot,
    player: &Player,
    theme: &Theme,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let track = snapshot.track.as_ref();
    let title = track
        .map(|track| track.name.clone())
        .unwrap_or_else(|| "".to_string());
    let credits = match track {
        Some(track) => home::artist_links(
            "stage-credits",
            track,
            12.,
            white(0.55),
            white(1.0),
            false,
            view,
            cx,
        ),
        None => div().into_any_element(),
    };
    let image = track
        .and_then(|track| track.album.image_url.clone())
        .filter(|url| !url.is_empty());
    let picture = match image {
        Some(url) => crate::lazy::art(
            "stage-track",
            &url,
            96,
            crate::lazy::ArtSize::Square(44.),
            |src| img(src).size_full().rounded(px(8.)).into_any_element(),
        ),
        None => div()
            .size(px(44.))
            .flex_shrink_0()
            .rounded(px(8.))
            .bg(white(0.08))
            .into_any_element(),
    };
    let shown = player_bar::shown_position(snapshot.position, snapshot.duration, view.scrub);
    let time = format!(
        "{} / {}",
        crate::clock(shown.as_millis() as i64),
        crate::clock(snapshot.duration.as_millis() as i64)
    );
    v_flex()
        .w_full()
        .flex_shrink_0()
        .px(px(48.))
        .pb(px(28.))
        .gap(px(10.))
        .child(scrubber(
            view,
            snapshot,
            14.,
            lighten(theme.primary, 0.35),
            view.settings.smoke,
            cx,
        ))
        .child(
            h_flex()
                .w_full()
                .gap(px(14.))
                .items_center()
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(12.))
                        .items_center()
                        .child(picture)
                        .child(
                            v_flex()
                                .min_w_0()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(14.))
                                        .font_bold()
                                        .text_color(white(1.0))
                                        .child(title),
                                )
                                .child(credits),
                        )
                        .children(track.and_then(|track| {
                            home::like_button(
                                "stage-like",
                                track,
                                17.,
                                white(0.6),
                                view,
                                theme,
                                cx,
                            )
                        }))
                        .children(track.map(|track| {
                            crate::song_menu::more_button(
                                "stage-menu",
                                track,
                                17.,
                                white(0.6),
                                white(0.12),
                                view,
                                cx,
                            )
                        })),
                )
                .child(div().flex_shrink_0().child(controls(snapshot, player, white(1.0), 22.)))
                .child(
                    h_flex()
                        .flex_1()
                        .justify_end()
                        .child(
                            div()
                                .text_size(px(11.5))
                                .font_features(crate::tabular())
                                .text_color(white(0.5))
                                .child(time),
                        ),
                ),
        )

        .into_any_element()
}

/// The wall's covers, the gaps between them, and how far one is from the
/// next, as MyGo lays them out.
const WALL_TILE: f32 = 112.;
const WALL_GAP: f32 = 14.;
const WALL_PITCH: f32 = WALL_TILE + WALL_GAP;

/// The wall: the song playing over every cover in the queue, which the
/// pointer moves every way.
#[allow(clippy::too_many_arguments)]
fn wall(
    view: &mut AppView,
    snapshot: &Snapshot,
    player: &Player,
    theme: &Theme,
    lang: Language,
    width: f32,
    height: f32,
    window: &Window,
    cx: &mut Context<AppView>,
) -> AnyElement {
    // The song starts under the tabs, which are over its left, and takes
    // a little under two fifths of the window.
    let song_height = (height * 0.36).clamp(200., 320.);
    let queue = snapshot.queue.len();
    let cols = wall_columns(queue, width);
    let rows = queue.div_ceil(cols);
    let plane_width = cols as f32 * WALL_PITCH - WALL_GAP;
    // A wall narrower than its room keeps in the middle; a wider one
    // starts at the same edge, and the pointer moves it on.
    let pad = ((width - plane_width) / 2.).max(48.);
    // The wall is a plane far larger than the window for a long queue. Only
    // rows and columns near the visible rectangle are built (the rest is
    // represented by fixed-size spacers that keep the plane's real extent),
    // so opening it never decodes or uploads hundreds of covers at once.
    center_wall(view, snapshot, cols, rows, pad, plane_width, window, cx);
    let viewport = view.wall_scroll.bounds();
    let vis_w = if f32::from(viewport.size.width) > 0. {
        f32::from(viewport.size.width)
    } else {
        width
    };
    let vis_h = if f32::from(viewport.size.height) > 0. {
        f32::from(viewport.size.height)
    } else {
        (height - NP_TABS_HEIGHT - song_height).max(WALL_TILE)
    };
    let offset = view.wall_scroll.offset();
    let left = -f32::from(offset.x);
    let top = -f32::from(offset.y);
    let overscan = 2isize;
    let col_at = |x: f32| ((x - pad) / WALL_PITCH).floor() as isize;
    let row_at = |y: f32| ((y - 36.) / WALL_PITCH).floor() as isize;
    let start_col = (col_at(left) - overscan).clamp(0, cols as isize) as usize;
    let end_col = (col_at(left + vis_w) + 1 + overscan).clamp(0, cols as isize) as usize;
    let start_row = (row_at(top) - overscan).clamp(0, rows as isize) as usize;
    let end_row = (row_at(top + vis_h) + 1 + overscan).clamp(0, rows as isize) as usize;
    let mut lines: Vec<AnyElement> = Vec::with_capacity(end_row - start_row + 2);
    if start_row > 0 {
        lines.push(
            div()
                .w_full()
                .h(px(start_row as f32 * WALL_PITCH - WALL_GAP))
                .flex_shrink_0()
                .into_any_element(),
        );
    }
    for row in start_row..end_row {
        let mut children: Vec<AnyElement> = Vec::with_capacity(end_col - start_col + 2);
        if start_col > 0 {
            children.push(
                div()
                    .w(px(start_col as f32 * WALL_PITCH - WALL_GAP))
                    .h(px(WALL_TILE))
                    .flex_shrink_0()
                    .into_any_element(),
            );
        }
        for col in start_col..end_col {
            let index = row * cols + col;
            if index < queue {
                children.push(wall_tile(snapshot, index, player, cx));
            }
        }
        if end_col < cols {
            children.push(
                div()
                    .w(px((cols - end_col) as f32 * WALL_PITCH - WALL_GAP))
                    .h(px(WALL_TILE))
                    .flex_shrink_0()
                    .into_any_element(),
            );
        }
        lines.push(
            h_flex()
                .gap(px(WALL_GAP))
                .flex_shrink_0()
                .children(children)
                .into_any_element(),
        );
    }
    if end_row < rows {
        lines.push(
            div()
                .w_full()
                .h(px((rows - end_row) as f32 * WALL_PITCH - WALL_GAP))
                .flex_shrink_0()
                .into_any_element(),
        );
    }
    let grid = v_flex()
        .id("np-wall")
        .flex_1()
        .min_h_0()
        .w_full()
        .gap(px(WALL_GAP))
        .items_start()
        .pt(px(36.))
        .pb(px(16.))
        .pl(px(pad))
        .pr(px(pad))
        .track_scroll(&view.wall_scroll)
        // The wall in `ui_wall.go` is a clipped plane with no bars: the
        // pointer and the wheel move it, and nothing is drawn over its covers.
        .overflow_x_scroll()
        .overflow_y_scroll()
        .on_scroll(cx.listener(|_, _: &ScrollEvent, _, cx| cx.notify()))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|view, event: &MouseDownEvent, _, cx| {
                let offset = view.wall_scroll.offset();
                view.wall_drag = Some(crate::app_view::WallDrag {
                    start_x: f32::from(event.position.x),
                    start_y: f32::from(event.position.y),
                    origin_x: f32::from(offset.x),
                    origin_y: f32::from(offset.y),
                    moved: false,
                });
                view.wall_dragged = false;
                cx.notify();
            }),
        )
        .on_mouse_move(cx.listener(|view, event: &MouseMoveEvent, _, cx| {
            if !event.dragging() {
                return;
            }
            let Some(drag) = view.wall_drag else {
                return;
            };
            let dx = f32::from(event.position.x) - drag.start_x;
            let dy = f32::from(event.position.y) - drag.start_y;
            if !drag.moved && dx.abs() < 4. && dy.abs() < 4. {
                return;
            }
            if let Some(drag) = view.wall_drag.as_mut() {
                drag.moved = true;
            }
            let max = view.wall_scroll.max_offset();
            let x = (drag.origin_x + dx).clamp(f32::from(-max.x), 0.);
            let y = (drag.origin_y + dy).clamp(f32::from(-max.y), 0.);
            view.wall_scroll.set_offset(Point {
                x: px(x),
                y: px(y),
            });
            view.wall_dragged = true;
            cx.notify();
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|view, _: &MouseUpEvent, _, cx| {
                if let Some(drag) = view.wall_drag.take() {
                    if !drag.moved {
                        view.wall_dragged = false;
                    }
                    cx.notify();
                }
            }),
        )
        .children(lines);
    v_flex()
        .flex_1()
        .min_h_0()
        .w_full()
        .pt(px(NP_TABS_HEIGHT))
        .child(wall_song(view, snapshot, theme, lang, song_height, cx))
        .child(grid)
        .child(wall_bar(view, snapshot, player, theme, view.settings.smoke, cx))

        .into_any_element()
}

/// How many covers wide the wall is: enough to fill the window without ever
/// growing wider than it, so columns stay aligned and never clip at an edge.
fn wall_columns(count: usize, width: f32) -> usize {
    if count == 0 {
        return 1;
    }
    let fit = (((width - 2. * 48. + WALL_GAP) / WALL_PITCH).floor() as usize).max(1);
    count.min(fit).max(1)
}

/// The cover of the song playing in the queue, if any.
fn playing_index(snapshot: &Snapshot) -> Option<usize> {
    if snapshot.at < 0 {
        return None;
    }
    snapshot.order.get(snapshot.at as usize).copied()
}

/// Brings the cover playing to the middle of the wall, once for each song,
/// as near as the wall goes. This is pure arithmetic over the grid's geometry
/// so it still works when most of the wall's tiles are not built.
#[allow(clippy::too_many_arguments)]
fn center_wall(
    view: &mut AppView,
    snapshot: &Snapshot,
    cols: usize,
    rows: usize,
    pad: f32,
    plane_width: f32,
    window: &Window,
    cx: &mut Context<AppView>,
) {
    let Some(track) = snapshot.track.as_ref() else {
        return;
    };
    let key = format!("{}\0{}", track.source.clone().unwrap_or_default(), track.id);
    if view.wall_at.as_deref() == Some(key.as_str()) {
        return;
    }
    let Some(index) = playing_index(snapshot) else {
        view.wall_at = Some(key);
        return;
    };
    let bounds = view.wall_scroll.bounds();
    if bounds.size.width <= px(0.) || bounds.size.height <= px(0.) {
        cx.defer_in(window, |_, _, cx| cx.notify());
        return;
    }
    let vw = f32::from(bounds.size.width);
    let vh = f32::from(bounds.size.height);
    let content_w = pad * 2. + plane_width;
    let content_h = 36. + rows as f32 * WALL_PITCH - WALL_GAP + 16.;
    let max_x = (content_w - vw).max(0.);
    let max_y = (content_h - vh).max(0.);
    let col = (index % cols.max(1)) as f32;
    let row = (index / cols.max(1)) as f32;
    let target_x = vw / 2. - (pad + col * WALL_PITCH + WALL_TILE / 2.);
    let target_y = vh / 2. - (36. + row * WALL_PITCH + WALL_TILE / 2.);
    let x = target_x.clamp(-max_x, 0.);
    let y = target_y.clamp(-max_y, 0.);
    let old = view.wall_scroll.offset();
    if (f32::from(old.x) - x).abs() > 0.5 || (f32::from(old.y) - y).abs() > 0.5 {
        view.wall_scroll.set_offset(Point {
            x: px(x),
            y: px(y),
        });
    }
    view.wall_at = Some(key);
}

/// The song playing, over the wall: its cover, its name, and the line sung
/// with the one coming next.
fn wall_song(
    view: &AppView,
    snapshot: &Snapshot,
    theme: &Theme,
    lang: Language,
    height: f32,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let track = snapshot.track.as_ref();
    let title = track
        .map(|track| track.name.clone())
        .unwrap_or_else(|| i18n::tr(lang, "Not Playing").into());
    let credits = match track {
        Some(track) => home::artist_links(
            "wall-credits",
            track,
            14.,
            white(0.6),
            white(1.0),
            true,
            view,
            cx,
        ),
        None => div().into_any_element(),
    };
    let cover = height - 48.;
    let picture = track
        .and_then(|track| track.album.image_url.clone())
        .filter(|url| !url.is_empty())
        .map(|url| {
            crate::lazy::art(
                "wall-song-cover",
                &url,
                600,
                crate::lazy::ArtSize::Square(cover),
                |src| img(src).size_full().rounded(px(16.)).into_any_element(),
            )
        })
        .unwrap_or_else(|| {
            div()
                .size(px(cover))
                .flex_shrink_0()
                .rounded(px(16.))
                .bg(white(0.08))
                .into_any_element()
        });
    let (sung, next) = snapshot
        .lyrics
        .as_ref()
        .filter(|lines| !lines.is_empty())
        .map(|lines| {
            let current = usize::try_from(jiyin_lyrics::index(lines, snapshot.position)).ok();
            match current {
                Some(index) => (
                    lines[index].text.clone(),
                    lines
                        .get(index + 1)
                        .map(|line| line.text.clone())
                        .unwrap_or_default(),
                ),
                None => (String::new(), String::new()),
            }
        })
        .unwrap_or_default();
    let mut column = v_flex()
        .w(px(440.))
        .flex_shrink(1.0)
        .min_w_0()
        .gap(px(4.))
        .child(
            h_flex()
                .w_full()
                .min_w_0()
                .gap(px(8.))
                .items_center()
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(26.))
                        .when(!crate::fonts::stage().family.is_empty(), |d| {
                            d.font_family(crate::fonts::stage().family)
                        })
                        .font_weight(crate::fonts::stage().font_weight())
                        .text_color(white(1.0))
                        .child(title),
                )
                .children(track.and_then(|track| {
                    home::like_button("wall-like", track, 20., white(0.7), view, theme, cx)
                }))
                .children(track.map(|track| {
                    crate::song_menu::more_button(
                        "wall-menu",
                        track,
                        20.,
                        white(0.7),
                        white(0.12),
                        view,
                        cx,
                    )
                })),
        )
        .child(credits);
    if !sung.is_empty() {
        column = column.child(
            div()
                .w_full()
                .mt(px(14.))
                .text_size(px(17.))
                .font_bold()
                .text_color(white(0.85))
                .child(sung),
        );
    }
    if !next.is_empty() {
        column = column.child(
            div()
                .truncate()
                .text_size(px(14.))
                .font_semibold()
                .text_color(white(0.38))
                .child(next),
        );
    }
    h_flex()
        .w_full()
        .h(px(height))
        .flex_shrink_0()
        .px(px(72.))
        .gap(px(36.))
        .justify_center()
        .items_center()
        .child(picture)
        .child(column)

        .into_any_element()
}

/// The controls along the foot of the wall: where the song is, the transport
/// between how far it has gone and how far it has left.
fn wall_bar(
    view: &AppView,
    snapshot: &Snapshot,
    player: &Player,
    theme: &Theme,
    smoke: bool,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let accent = lighten(theme.primary, 0.35);
    let position = player_bar::shown_position(snapshot.position, snapshot.duration, view.scrub);
    let remaining = snapshot.duration.saturating_sub(position);
    v_flex()
        .w_full()
        .flex_shrink_0()
        .px(px(48.))
        .pb(px(24.))
        .gap(px(10.))
        .child(scrubber(view, snapshot, 14., accent, smoke, cx))
        .child(
            h_flex()
                .w_full()
                .gap(px(14.))
                .items_center()
                .child(
                    h_flex().flex_1().min_w_0().child(
                        div()
                            .text_size(px(11.5))
                            .font_features(crate::tabular())
                            .text_color(white(0.5))
                            .child(crate::clock(position.as_millis() as i64)),
                    ),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .child(controls(snapshot, player, white(1.0), 22.)),
                )
                .child(
                    h_flex().flex_1().min_w_0().justify_end().child(
                        div()
                            .text_size(px(11.5))
                            .font_features(crate::tabular())
                            .text_color(white(0.5))
                            .child(format!("-{}", crate::clock(remaining.as_millis() as i64))),
                    ),
                ),
        )

        .into_any_element()
}

/// One cover on the wall: a click plays it, and the one playing is ringed.
fn wall_tile(
    snapshot: &Snapshot,
    index: usize,
    player: &Player,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let track = &snapshot.queue[index];
    let playing = playing_index(snapshot) == Some(index);
    let jump = !playing && !track.unavailable;
    let player = player.clone();
    let picture = match track
        .album
        .image_url
        .as_deref()
        .filter(|url| !url.is_empty())
    {
        Some(url) => crate::lazy::art(
            format!("wall-{index}"),
            url,
            224,
            crate::lazy::ArtSize::Square(WALL_TILE),
            |src| img(src).size_full().rounded(px(12.)).into_any_element(),
        ),
        None => div()
            .size(px(WALL_TILE))
            .rounded(px(12.))
            .bg(white(0.08))
            .flex()
            .items_center()
            .justify_center()
            .child(
                Icon::new(IconName::Music)
                    .size(px(28.))
                    .text_color(white(0.5)),
            )
            .into_any_element(),
    };
    div()
        .id(("np-wall-tile", index))
        .flex_shrink_0()
        .rounded(px(12.))
        .when(playing, |tile| tile.border_2().border_color(white(0.9)))
        .when(!playing, |tile| {
            tile.cursor_pointer().hover(|tile| tile.opacity(0.82))
        })
        .when(track.unavailable, |tile| tile.opacity(0.4))
        .child(picture)
        .on_click(cx.listener(move |view, _, _, cx| {
            // A tile let go of after the wall was dragged stays a pan.
            if view.wall_dragged {
                view.wall_dragged = false;
                return;
            }
            if jump {
                player.jump(index);
                cx.notify();
            }
        }))

        .into_any_element()
}

/// The whole queue in play order, the track playing marked among the others:
/// a click plays one there, and the list stays as it is.
fn queue(
    snapshot: &Snapshot,
    player: &Player,
    lang: Language,
    view: &mut AppView,
    window: &Window,
    cx: &mut Context<AppView>,
) -> AnyElement {
    if snapshot.order.is_empty() {
        view.queue_at = -1;
        return message(i18n::tr(lang, "Nothing queued yet."));
    }
    // Opened, it shows the track playing at its top; after, it follows it
    // as little as keeps it in view, as `queuePane` in `ui_nowplaying.go`
    // scrolls it. Rows are a constant pitch of 60 (58 high plus a 2 gap),
    // so where the playing track lies is arithmetic — the list is windowed
    // and the row may not be built.
    const TOP_PAD: f32 = 8.;
    const ROW_PITCH: f32 = 60.;
    const ROW_BODY: f32 = 58.;
    let total = snapshot.order.len();
    let at = snapshot.at;
    if at < 0 {
        view.queue_at = -1;
    } else if view.queue_at != at {
        let bounds = view.queue_scroll.bounds();
        if bounds.size.height > px(0.) {
            let reach = view.queue_scroll.max_offset().y;
            let expected = (total as f32 * ROW_PITCH + TOP_PAD + 40. - f32::from(bounds.size.height)).max(0.);
            if (f32::from(reach) - expected).abs() > 4. {
                // The content height has not caught up with the queue yet:
                // the next frame knows how far it can scroll.
                cx.defer_in(window, |_, _, cx| cx.notify());
            } else {
                let row_top = TOP_PAD + at as f32 * ROW_PITCH;
                let base = view.queue_scroll.offset();
                let cur = -f32::from(base.y);
                let view_h = f32::from(bounds.size.height);
                let target = if view.queue_at < 0 {
                    -(row_top - TOP_PAD)
                } else if row_top < cur {
                    -(row_top - TOP_PAD)
                } else if row_top + ROW_BODY > cur + view_h {
                    -(row_top + ROW_BODY + TOP_PAD - view_h)
                } else {
                    f32::from(base.y)
                };
                view.queue_scroll.set_offset(Point {
                    x: base.x,
                    y: px(target).max(-reach).min(px(0.)),
                });
                view.queue_at = at;
            }
        } else {
            cx.defer_in(window, |_, _, cx| cx.notify());
        }
    }
    let token = format!(
        "np-queue:{}",
        snapshot
            .order
            .first()
            .map(|&index| snapshot.queue[index].id.as_str())
            .unwrap_or("")
    );
    let viewport = view.queue_scroll.bounds();
    let (start, end) = crate::list_window::range(
        &token,
        f32::from(view.queue_scroll.offset().y),
        f32::from(viewport.origin.y),
        f32::from(viewport.size.height),
        ROW_PITCH,
        total,
        4,
        TOP_PAD,
    );
    let mut rows: Vec<AnyElement> = Vec::with_capacity(end - start + 3);
    rows.push(crate::list_window::Probe::new(token).into_any_element());
    if start > 0 {
        rows.push(
            div()
                .w_full()
                .h(px(TOP_PAD + start as f32 * ROW_PITCH))
                .flex_shrink_0()
                .into_any_element(),
        );
    } else {
        // The scroller's own top padding sits below the probe.
        rows.push(
            div()
                .w_full()
                .h(px(TOP_PAD))
                .flex_shrink_0()
                .into_any_element(),
        );
    }
    for row in start..end {
        let index = snapshot.order[row];
        rows.push(
            v_flex()
                .w_full()
                .h(px(ROW_PITCH))
                .pb(px(ROW_PITCH - ROW_BODY))
                .flex_shrink_0()
                .child(queue_row(snapshot, row, index, player, view, cx))
                .into_any_element(),
        );
    }
    if end < total {
        rows.push(
            div()
                .w_full()
                .h(px((total - end) as f32 * ROW_PITCH))
                .flex_shrink_0()
                .into_any_element(),
        );
    }
    let scroller = v_flex()
        .id("np-queue")
        .relative()
        .size_full()
        .pr(px(crate::scrollbar::GUTTER))
        .pb(px(40.))
        .track_scroll(&view.queue_scroll)
        .children(rows)
        .overflow_y_scroll();
    div()
        .relative()
        .w_full()
        .flex_1()
        .min_h_0()
        .child(scroller)
        .child(
            crate::scrollbar::vertical(
                "np-queue-bar",
                &view.queue_scroll,
                crate::scrollbar::BarInsets::default(),
            )
            .on_dark(true),
        )

        .into_any_element()
}

fn queue_row(
    snapshot: &Snapshot,
    row: usize,
    index: usize,
    player: &Player,
    view: &AppView,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let track = &snapshot.queue[index];
    let playing = snapshot.at >= 0 && row == snapshot.at as usize;
    let jump = !playing && !track.unavailable;
    let player = player.clone();
    let hover = white(0.08);
    let cover = match track
        .album
        .image_url
        .as_deref()
        .filter(|url| !url.is_empty())
    {
        Some(url) => crate::lazy::art(
            format!("queue-{index}"),
            url,
            96,
            crate::lazy::ArtSize::Square(42.),
            |src| img(src).size_full().rounded(px(7.)).into_any_element(),
        ),
        None => div()
            .size(px(42.))
            .flex_shrink_0()
            .rounded(px(7.))
            .bg(white(0.08))
            .into_any_element(),
    };
    let menu = crate::song_menu::SongMenu::new(track, "", view, cx);
    h_flex()
        .id(("np-queue-row", row))
        .w_full()
        .h(px(58.))
        .flex_shrink_0()
        .px(px(10.))
        .gap(px(14.))
        .items_center()
        .rounded(px(12.))
        .when(playing, |row| row.bg(white(0.12)))
        .when(!playing, |row| {
            row.cursor_pointer().hover(move |row| row.bg(hover))
        })
        .when(track.unavailable, |row| row.opacity(0.4))
        .child(cover)
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(3.))
                .child(
                    div()
                        .truncate()
                        .text_size(px(14.))
                        .font_medium()
                        .text_color(white(1.0))
                        .child(track.name.clone()),
                )
                .child(home::artist_links(
                    &format!("queue-{row}-credits"),
                    track,
                    12.5,
                    white(0.55),
                    white(1.0),
                    false,
                    view,
                    cx,
                )),
        )
        .child(
            div()
                .text_size(px(12.))
                .font_features(crate::tabular())
                .text_color(white(0.4))
                .child(crate::clock(track.duration)),
        )
        .on_click(move |_, _, _| {
            if jump {
                player.jump(index);
            }
        })
        .context_menu(menu.open())

        .into_any_element()
}

