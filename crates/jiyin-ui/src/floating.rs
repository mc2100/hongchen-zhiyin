//! Native desktop floating lyrics overlay: a small, always-on-top,
//! click-through-when-locked window drawn by GPUI's D3D11 renderer.
//!
//! Everything in this file is lightweight and always part of the app. Heavy
//! capabilities (translation models, pronunciation dictionaries, Folia
//! effects, WebView2) are settings-gated and live in their own modules; while
//! their switches are off they create no threads, no requests and no windows.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use jiyin_lyrics::Line;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::settings::{
    parse_hex_rgba, FloatingAlign, FloatingBarColorMode, FloatingBarStyle, FloatingKaraoke,
    FloatingKaraokeFallback, FloatingLyricFit, FloatingOrientation, FloatingRhythmStyle, FloatingSettings,
    FloatingToolbarSide, FloatingTopmost, Language, TranslationMode,
};
use crate::floating_art::{self, JellyColors, JellyTuning};
use crate::floating_params as fp;
use crate::AppView;

/// Returns the raw Win32 handle of a GPUI window, if it is a Win32 window.
pub(crate) fn window_hwnd(window: &Window) -> Option<isize> {
    let handle = <Window as HasWindowHandle>::window_handle(window).ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(win32) => Some(win32.hwnd.get()),
        _ => None,
    }
}

fn color(hex: &str, opacity: f32, fallback: [u8; 4]) -> Hsla {
    let [r, g, b, a] = parse_hex_rgba(hex).unwrap_or(fallback);
    let alpha = ((a as f32 / 255.0) * opacity.clamp(0.0, 1.0) * 255.0).round() as u32;
    let packed = ((r as u32) << 24) | ((g as u32) << 16) | ((b as u32) << 8) | alpha;
    rgba(packed).into()
}

fn font_family(settings: &FloatingSettings) -> SharedString {
    let family = settings.font_family.trim();
    if family.is_empty() {
        SharedString::from("Microsoft YaHei UI")
    } else {
        SharedString::from(family.to_string())
    }
}

fn window_bounds_from_settings(settings: &FloatingSettings, cx: &mut App) -> Bounds<Pixels> {
    let (mut x, mut y) = (settings.x, settings.y);
    let (w, h) = (settings.width, settings.height);
    if !settings.position_set {
        if let Some(display) = cx.primary_display() {
            let b = display.visible_bounds();
            let bw = f32::from(b.size.width);
            let bh = f32::from(b.size.height);
            x = f32::from(b.origin.x) + (bw - w).max(0.0) / 2.0;
            y = f32::from(b.origin.y)
                + (bh * 0.76).min((bh - h - 24.0).max(24.0)).max(0.0);
        } else {
            x = 640.0;
            y = 720.0;
        }
    }
    Bounds {
        origin: point(px(x), px(y)),
        size: size(px(w), px(h)),
    }
}

fn overlay_options(settings: &FloatingSettings, cx: &mut App) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(window_bounds_from_settings(settings, cx))),
        titlebar: None,
        focus: false,
        show: true,
        kind: WindowKind::PopUp,
        is_movable: false,
        app_owns_titlebar_drag: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..WindowOptions::default()
    }
}

/// Centre (in logical overlay coordinates) of the toolbar band — the exact
/// same slot the toolbar occupies when visible, even while locked/hidden.
/// The unlock hotzone is pinned here so users can always reach it by moving
/// to the toolbar's centre instead of guessing the overlay's centre.
fn toolbar_unlock_anchor(f: &FloatingSettings) -> (f32, f32) {
    let vertical = f.orientation == FloatingOrientation::Vertical;
    let tb = toolbar_metrics(f, vertical);
    let bars = bars_total(f);
    if vertical {
        let x = if f.toolbar_side == FloatingToolbarSide::Right {
            (f.width - bars - tb.thickness) + tb.thickness * 0.5
        } else {
            bars + tb.thickness * 0.5
        };
        (x, f.height * 0.5)
    } else {
        let y = if f.toolbar_side == FloatingToolbarSide::Bottom {
            (f.height - bars - tb.thickness) + tb.thickness * 0.5
        } else {
            bars + tb.thickness * 0.5
        };
        (f.width * 0.5, y)
    }
}

fn hotzone_options(settings: &FloatingSettings, cx: &mut App) -> WindowOptions {
    // The unlock icon always sits in the exact centre of the toolbar band.
    let hot_size = 44.0_f32;
    let b = window_bounds_from_settings(settings, cx);
    let (ax, ay) = toolbar_unlock_anchor(settings);
    let x = f32::from(b.origin.x) + ax - hot_size / 2.0;
    let y = f32::from(b.origin.y) + ay - hot_size / 2.0;
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: point(px(x), px(y)),
            size: size(px(hot_size), px(hot_size)),
        })),
        titlebar: None,
        focus: false,
        show: true,
        kind: WindowKind::PopUp,
        is_movable: false,
        app_owns_titlebar_drag: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..WindowOptions::default()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum GestureKind {
    Move,
    ResizeTL,
    ResizeTR,
    ResizeBL,
    ResizeBR,
}

#[derive(Clone, Copy)]
struct Gesture {
    kind: GestureKind,
    start_cursor: (i32, i32),
    start_rect: (i32, i32, i32, i32),
}

#[derive(Clone)]
struct Glyph {
    text: String,
    /// 0 = unplayed, 1 = played, between = smooth progress fill.
    fill: f32,
    /// 实测的字形自然宽度（px，按当前字号/字体）。主文字与阴影共用同一
    /// 字格几何，避免估算宽度与实际字体不一致导致阴影被挤走/累积偏移。
    adv: f32,
}

fn advance_units(text: &str) -> f32 {
    text.chars()
        .map(|c| if c.is_ascii() { 0.56 } else { 1.0 })
        .sum::<f32>()
}

fn glyph_advance(text: &str, size: f32, spacing: f32, vertical: bool) -> f32 {
    let n = text.chars().count().max(1) as f32;
    if vertical {
        n * size * 1.12 + spacing * (n - 1.0)
    } else {
        advance_units(text) * size + spacing * (n - 1.0)
    }
}

fn push_units(
    raw: &mut Vec<Glyph>,
    text: &str,
    ratio: f32,
    smooth: bool,
    vertical: bool,
    split_horizontal: bool,
) {
    let ratio = ratio.clamp(0.0, 1.0);
    if vertical || split_horizontal {
        let chars: Vec<char> = text
            .chars()
            .filter(|c| !vertical || !c.is_whitespace())
            .collect();
        let n = chars.len().max(1) as f32;
        for (i, c) in chars.into_iter().enumerate() {
            let fill = if smooth {
                (ratio * n - i as f32).clamp(0.0, 1.0)
            } else if ratio * n > i as f32 + 1e-6 {
                1.0
            } else {
                0.0
            };
            raw.push(Glyph { text: c.to_string(), fill, adv: 0.0 });
        }
    } else {
        let fill = if smooth {
            ratio
        } else if ratio >= 0.999 {
            1.0
        } else {
            0.0
        };
        raw.push(Glyph { text: text.to_string(), fill, adv: 0.0 });
    }
}

fn glyphs_for_line(
    line: &Line,
    pos: Duration,
    active: bool,
    karaoke: FloatingKaraoke,
    fallback: FloatingKaraokeFallback,
    vertical: bool,
    replace_text: Option<&str>,
) -> Vec<Glyph> {
    let mut raw: Vec<Glyph> = Vec::new();
    let fraction = if active && pos >= line.at {
        let total = line.end.saturating_sub(line.at).as_secs_f64().max(0.05);
        (pos.saturating_sub(line.at).as_secs_f64() / total).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let smooth = karaoke == FloatingKaraoke::Progress;
    let text = replace_text.unwrap_or(&line.text);
    if replace_text.is_some() || karaoke == FloatingKaraoke::Line {
        let fill = if active && pos >= line.at {
            if karaoke == FloatingKaraoke::Line || replace_text.is_some() && smooth {
                1.0
            } else if smooth {
                fraction
            } else if fallback == FloatingKaraokeFallback::Line {
                1.0
            } else {
                fraction
            }
        } else {
            0.0
        };
        let ratio = if active && pos >= line.at {
            if karaoke == FloatingKaraoke::Line {
                1.0
            } else if replace_text.is_some() && !smooth {
                fraction
            } else {
                fill
            }
        } else {
            0.0
        };
        push_units(&mut raw, text, ratio, smooth, vertical, !vertical || vertical);
        return raw;
    }
    if !active || pos < line.at {
        push_units(&mut raw, &line.text, 0.0, false, vertical, vertical);
        return raw;
    }
    if karaoke == FloatingKaraoke::Line {
        push_units(&mut raw, &line.text, 1.0, false, vertical, vertical);
        return raw;
    }
    if !line.words.is_empty() {
        for word in &line.words {
            if smooth {
                let wf = if pos >= word.start {
                    let d = word.end.saturating_sub(word.start).as_secs_f64().max(0.05);
                    ((pos.saturating_sub(word.start).as_secs_f64() / d).clamp(0.0, 1.0)) as f32
                } else {
                    0.0
                };
                push_units(&mut raw, &word.text, wf, true, vertical, vertical);
            } else {
                let wf = if pos >= word.start { 1.0 } else { 0.0 };
                push_units(&mut raw, &word.text, wf, false, vertical, vertical);
            }
        }
        return raw;
    }
    // No per-word timing: use the chosen fallback.
    if fallback == FloatingKaraokeFallback::Line {
        push_units(&mut raw, &line.text, 1.0, false, vertical, vertical);
    } else {
        push_units(&mut raw, &line.text, fraction, smooth, vertical, true);
    }
    raw
}

fn styled_glyph_text(text: &str, fg: Hsla, settings: &FloatingSettings, size: f32) -> Div {
    div()
        .text_size(px(size))
        .line_height(px(size * 1.12))
        .font_family(font_family(settings))
        .font_weight(FontWeight(settings.font_weight as f32))
        .text_color(fg)
        .child(text.to_string())
}

/// 标点/符号判定：仅用于竖排「符号右旋 90°」开关。字母、数字、汉字与空白
/// 永不旋转；其余 ASCII 标点、CJK 标点、全角标点与常见音乐/装饰符号视为符号。
fn is_vertical_rotatable_symbol(c: char) -> bool {
    if c.is_alphanumeric() || c.is_whitespace() || c.is_control() {
        return false;
    }
    if c.is_ascii_punctuation() {
        return true;
    }
    matches!(
        c as u32,
        0x00A1..=0x00BF
            | 0x2010..=0x2027
            | 0x2030..=0x205E
            | 0x3001..=0x303F
            | 0xFF01..=0xFF0F
            | 0xFF1A..=0xFF20
            | 0xFF3B..=0xFF40
            | 0xFF5B..=0xFF65
    ) || matches!(
        c,
        '♪' | '♫' | '♩' | '♬' | '★' | '☆' | '→' | '←' | '↑' | '↓' | '…' | '—' | '·' | '～'
    )
}

/// 该 Glyph 是否应按竖排符号开关顺时针旋转 90°。只对单个符号字符生效。
fn glyph_rotated(glyph: &Glyph, vertical: bool, settings: &FloatingSettings) -> bool {
    if !vertical || !settings.rotate_symbols {
        return false;
    }
    let mut chars = glyph.text.chars();
    matches!((chars.next(), chars.next()), (Some(c), None) if is_vertical_rotatable_symbol(c))
}

/// 用 GPUI 的字形变换把单个字符绕字格中心顺时针旋转 90°。布局仍由外层
/// 固定字格（未旋转时的实测字宽/行高）决定，因此阴影偏移、描边、进度裁剪
/// 与窗口尺寸全部继续按未旋转的原始几何识别。
fn rotated_glyph_layer(
    text: &str,
    fg: Hsla,
    settings: &FloatingSettings,
    size: f32,
    w: f32,
    h: f32,
) -> AnyElement {
    let text = text.to_string();
    let family = font_family(settings);
    let weight = settings.font_weight;
    canvas(
        move |_, _, _| {},
        move |bounds, _, window, cx| {
            let mut font = Font::default();
            if !family.is_empty() {
                font.family = family.clone();
            }
            font.weight = FontWeight(weight as f32);
            let run = TextRun {
                len: text.len(),
                font,
                color: fg,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let shaped = window
                .text_system()
                .shape_line(text.into(), px(size), &[run], None);
            let line_h = px(size * 1.12);
            let adv = shaped.width();
            let ox = bounds.origin.x + (bounds.size.width - adv) * 0.5;
            let oy = bounds.origin.y + (bounds.size.height - line_h) * 0.5;
            let sf = window.scale_factor();
            let center = bounds.center();
            let pivot = point(
                ScaledPixels(f32::from(center.x) * sf),
                ScaledPixels(f32::from(center.y) * sf),
            );
            let back = point(
                ScaledPixels(-f32::from(center.x) * sf),
                ScaledPixels(-f32::from(center.y) * sf),
            );
            let transform = TransformationMatrix::unit()
                .translate(pivot)
                .rotate(Radians(std::f32::consts::FRAC_PI_2))
                .translate(back);
            let _ = shaped.paint_transformed(
                point(ox, oy),
                line_h,
                TextAlign::Left,
                None,
                transform,
                window,
                cx,
            );
        },
    )
    .absolute()
    .left_0()
    .top_0()
    .w(px(w))
    .h(px(h))
    .into_any_element()
}

/// 主文字 / 阴影 / 描边共用的单字形绘制：普通字符走原文本节点，竖排符号
/// 走旋转画布。`w`/`h` 始终是未旋转几何下的盒子尺寸。
fn glyph_layer(
    text: &str,
    fg: Hsla,
    settings: &FloatingSettings,
    size: f32,
    w: f32,
    h: f32,
    rotated: bool,
) -> AnyElement {
    if rotated {
        rotated_glyph_layer(text, fg, settings, size, w, h)
    } else {
        styled_glyph_text(text, fg, settings, size).into_any_element()
    }
}

/// 实际测量一行歌词在当前字体/字号下的渲染宽度（含字间距），用于滚动兜底。
/// 之前用「每字 1em / 半角 0.56em」估算，真实字体更宽时会误判为不溢出，
/// 结果既没有滚动、又按居中对齐把首字/末字裁掉。这里按真实 shaping 宽度计算，
/// 并做小缓存避免每帧重复整形。
fn measure_line_width(
    text: &str,
    size: f32,
    spacing: f32,
    settings: &FloatingSettings,
    window: &Window,
) -> f32 {
    use std::collections::HashMap;
    thread_local! {
        static W_CACHE: RefCell<HashMap<(String, u32, u16, SharedString), f32>> =
            RefCell::new(HashMap::new());
    }
    let family = font_family(settings);
    let weight = settings.font_weight;
    let key = (text.to_string(), size.to_bits(), weight, family.clone());
    if let Some(w) = W_CACHE.with(|c| c.borrow().get(&key).copied()) {
        return w;
    }
    let mut font = Font::default();
    if !family.is_empty() {
        font.family = family;
    }
    font.weight = FontWeight(weight as f32);
    let run = TextRun {
        len: text.len(),
        font,
        color: rgba(0xFFFFFFFF).into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let shaped = window
        .text_system()
        .shape_line(text.to_string().into(), px(size), &[run], None);
    let w = f32::from(shaped.width())
        + spacing * text.chars().count().saturating_sub(1) as f32;
    W_CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() > 512 {
            c.clear();
        }
        c.insert(key, w);
    });
    w
}

fn char_advance_cached(c: char, size: f32, settings: &FloatingSettings, window: &Window) -> f32 {
    use std::collections::HashMap;
    thread_local! {
        static C_W_CACHE: RefCell<HashMap<(u32, u32, u16, SharedString), f32>> =
            RefCell::new(HashMap::new());
    }
    let family = font_family(settings);
    let weight = settings.font_weight;
    let key = (c as u32, size.to_bits(), weight, family.clone());
    if let Some(w) = C_W_CACHE.with(|cache| cache.borrow().get(&key).copied()) {
        return w;
    }
    let mut font = Font::default();
    if !family.is_empty() {
        font.family = family;
    }
    font.weight = FontWeight(weight as f32);
    let s = c.to_string();
    let run = TextRun {
        len: s.len(),
        font,
        color: rgba(0xFFFFFFFF).into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let shaped = window
        .text_system()
        .shape_line(s.clone().into(), px(size), &[run], None);
    let mut w = f32::from(shaped.width());
    if !(w.is_finite() && w > 0.05) {
        w = advance_units(&s) * size;
    }
    C_W_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        if cache.len() > 1024 {
            cache.clear();
        }
        cache.insert(key, w);
    });
    w
}

/// 把一行 Glyph 统一拆成「单字符 Glyph」并写入实测字宽。
/// 横排歌词（Progress / Even / 整行）在非当前句或按词进度时可能是一个
/// 整句/整词 Glyph；主文字与阴影都必须落到完全相同的单字格上，否则阴影
/// 按估算宽度逐字摆放会与实际字体宽度累积错位（看起来被挤走、越叠越长）。
fn expand_glyphs(
    glyphs: Vec<Glyph>,
    size: f32,
    settings: &FloatingSettings,
    window: &Window,
    vertical: bool,
) -> Vec<Glyph> {
    let mut out = Vec::with_capacity(glyphs.iter().map(|g| g.text.chars().count()).sum());
    for g in glyphs {
        let chars: Vec<char> = g
            .text
            .chars()
            .filter(|c| !vertical || !c.is_whitespace())
            .collect();
        let n = chars.len();
        if n == 0 {
            continue;
        }
        let smooth_partial = g.fill > 0.001 && g.fill < 0.999 && n > 1;
        for (i, c) in chars.into_iter().enumerate() {
            let fill = if smooth_partial {
                (g.fill * n as f32 - i as f32).clamp(0.0, 1.0)
            } else {
                g.fill
            };
            let adv = char_advance_cached(c, size, settings, window);
            out.push(Glyph { text: c.to_string(), fill, adv });
        }
    }
    out
}

/// A row (horizontal) or column (vertical) of glyphs all painted in one solid
/// colour, used for shadow / outline copies underneath the main text.
fn text_row(
    glyphs: &[Glyph],
    solid: Option<Hsla>,
    settings: &FloatingSettings,
    size: f32,
    played: Hsla,
    unplayed: Hsla,
    vertical: bool,
) -> Div {
    let line_h = size * 1.12;
    let children: Vec<AnyElement> = glyphs
        .iter()
        .map(|glyph| {
            let fg = solid.unwrap_or(if glyph.fill >= 0.999 { played } else { unplayed });
            let (cw, ch) = if vertical {
                (line_h, line_h)
            } else {
                (glyph.adv.max(1.0), line_h)
            };
            let rotated = glyph_rotated(glyph, vertical, settings);
            div()
                .relative()
                .flex_shrink_0()
                .w(px(cw))
                .h(px(ch))
                .flex()
                .items_center()
                .justify_center()
                .child(glyph_layer(&glyph.text, fg, settings, size, cw, ch, rotated))
                .into_any_element()
        })
        .collect();
    let row = if vertical { v_flex() } else { h_flex() };
    row.gap(px(settings.letter_spacing_px(size).max(0.0)))
        .items_center()
        .children(children)
}

/// The main karaoke text. Fully played/unplayed glyphs keep their natural
/// layout; partially filled glyphs (Progress mode) draw the unplayed glyph and
/// overlay a played-colour copy clipped to the current percentage.
fn main_text_row(
    glyphs: &[Glyph],
    settings: &FloatingSettings,
    size: f32,
    played: Hsla,
    unplayed: Hsla,
    vertical: bool,
) -> Div {
    let spacing = settings.letter_spacing_px(size).max(0.0);
    let line_h = size * 1.12;
    let children: Vec<AnyElement> = glyphs
        .iter()
        .map(|glyph| {
            let fill = glyph.fill.clamp(0.0, 1.0);
            // 统一单字格：横排格宽=实测字宽，竖排格宽=行高，主文字/阴影
            // 完全同一几何，逐字中心缩放不会产生任何横向偏移累积。
            let (cw, ch) = if vertical {
                (line_h, line_h)
            } else {
                (glyph.adv.max(1.0), line_h)
            };
            let rotated = glyph_rotated(glyph, vertical, settings);
            let base = glyph_layer(&glyph.text, unplayed, settings, size, cw, ch, rotated);
            let base_cell = div()
                .relative()
                .flex_shrink_0()
                .w(px(cw))
                .h(px(ch))
                .flex()
                .items_center()
                .justify_center()
                .child(base);
            if fill <= 0.001 {
                return base_cell.into_any_element();
            }
            if fill >= 0.999 {
                return div()
                    .relative()
                    .flex_shrink_0()
                    .w(px(cw))
                    .h(px(ch))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(glyph_layer(&glyph.text, played, settings, size, cw, ch, rotated))
                    .into_any_element();
            }
            let adv = glyph.adv.max(1.0);
            let over = glyph_layer(&glyph.text, played, settings, size, cw, ch, rotated);
            // 进行中的卡拉OK覆盖层必须与底层共用同一个「整格 + 居中」几何：
            // 覆盖层只在左上角限宽/限高裁剪，内部仍是完整的 cw×ch 居中字格。
            // 之前把 over 直接绝对定位到 (cw-adv)/2 左上角，小字号下实测字宽
            // 与像素取整稍有偏差，进度到达该字时就会横向跳一段距离。
            let clip_w = if vertical { cw } else { (cw * fill).max(0.0) };
            let clip_h = if vertical { (ch * fill).max(0.0) } else { ch };
            div()
                .relative()
                .flex_shrink_0()
                .w(px(cw))
                .h(px(ch))
                .flex()
                .items_center()
                .justify_center()
                .child(glyph_layer(&glyph.text, unplayed, settings, size, cw, ch, rotated))
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .w(px(clip_w))
                        .h(px(clip_h))
                        .overflow_hidden()
                        .child(
                            div()
                                .relative()
                                .w(px(cw))
                                .h(px(ch))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(over),
                        ),
                )
                .into_any_element()
        })
        .collect();
    let row = if vertical { v_flex() } else { h_flex() };
    row.gap(px(spacing)).items_center().children(children)
}

/// Shadow copy laid out on the SAME fixed cells as the main row: every glyph
/// keeps its original cell centre, so the enlarged/shrunk shadow glyph scales
/// around its own centre instead of pushing the whole line sideways when its
/// advance changes.
fn shadow_row(
    glyphs: &[Glyph],
    settings: &FloatingSettings,
    size: f32,
    sh_size: f32,
    solid: Hsla,
    vertical: bool,
) -> Div {
    let spacing = settings.letter_spacing_px(size).max(0.0);
    let line_h = size * 1.12;
    let ratio = if size > 0.01 { sh_size / size } else { 1.0 };
    let cell = |glyph: &Glyph, cw: f32, ch: f32| -> AnyElement {
        // 阴影字形围绕「与主文字完全相同的字格中心」缩放：
        // 主文字自然宽度（glyph.adv）× 缩放比例 得到阴影自然宽度，
        // 再用 (格宽 - 阴影宽)/2 绝对居中；横竖排、正文/译文/注音共用。
        let inner_w = if glyph.adv > 0.1 {
            glyph.adv * ratio
        } else {
            advance_units(&glyph.text) * sh_size
        };
        let inner_h = sh_size * 1.12;
        let left = (cw - inner_w) * 0.5;
        let top = (ch - inner_h) * 0.5;
        let rotated = glyph_rotated(glyph, vertical, settings);
        div()
            .relative()
            .flex_shrink_0()
            .w(px(cw))
            .h(px(ch))
            .child(
                div()
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    .w(px(inner_w.max(1.0)))
                    .h(px(inner_h))
                    .child(glyph_layer(
                        &glyph.text,
                        solid,
                        settings,
                        sh_size,
                        inner_w.max(1.0),
                        inner_h,
                        rotated,
                    )),
            )
            .into_any_element()
    };
    let children: Vec<AnyElement> = glyphs
        .iter()
        .map(|glyph| {
            let (cw, ch) = if vertical {
                (line_h, line_h)
            } else {
                (glyph.adv.max(1.0), line_h)
            };
            cell(glyph, cw, ch)
        })
        .collect();
    let row = if vertical { v_flex() } else { h_flex() };
    row.gap(px(spacing)).items_center().children(children)
}

/// Paints a line with a Photoshop-style drop shadow (angle, distance, blur,
/// size, opacity) and optional 8-way text outline underneath the main glyphs.
/// An invisible base copy reserves the exact layout size so absolute copies
/// line up pixel for pixel.
fn layered_text(
    glyphs: &[Glyph],
    settings: &FloatingSettings,
    size: f32,
    played: Hsla,
    unplayed: Hsla,
    vertical: bool,
) -> AnyElement {
    if glyphs.is_empty() {
        return div().into_any_element();
    }
    let layout = main_text_row(glyphs, settings, size, played, unplayed, vertical).opacity(0.0);
    let mut stack = div().relative().child(layout);

    if settings.shadow && settings.shadow_opacity > 0.0 {
        let rad = settings.shadow_angle.to_radians();
        let dist_px = settings.shadow_distance_px(size);
        let dx = dist_px * rad.cos();
        let dy = dist_px * rad.sin();
        // No whole-line centring offset: each shadow glyph already sits in its
        // own main-text cell and scales around its own centre (see shadow_row).
        let sh_size = size * settings.shadow_size;
        let blur = settings.shadow_blur.max(0.0);
        let shadow_at = |ox: f32, oy: f32, opacity: f32| -> AnyElement {
            let c = color(&settings.shadow_color, opacity, [0, 0, 0, 255]);
            div()
                .absolute()
                .left(px(dx + ox))
                .top(px(dy + oy))
                .child(shadow_row(glyphs, settings, size, sh_size, c, vertical))
                .into_any_element()
        };
        if blur <= 0.5 {
            stack = stack.child(shadow_at(0.0, 0.0, settings.shadow_opacity));
        } else {
            // Soft blur simulated by a low-alpha ring of offset copies plus a
            // stronger core, giving a soft Photoshop-like drop shadow.
            let radius = blur * 0.5;
            let ring_alpha = (settings.shadow_opacity * 0.16).clamp(0.0, 1.0);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                stack = stack.child(shadow_at(a.cos() * radius, a.sin() * radius, ring_alpha));
            }
            let inner = radius * 0.5;
            for i in 0..4 {
                let a = (i as f32 + 0.5) * std::f32::consts::TAU / 4.0;
                stack = stack.child(shadow_at(a.cos() * inner, a.sin() * inner, ring_alpha * 0.8));
            }
            stack = stack.child(shadow_at(0.0, 0.0, settings.shadow_opacity * 0.58));
        }
    }

    if settings.text_stroke && settings.stroke_width > 0.0 {
        let stroke_col = color(&settings.stroke_color, 1.0, [0, 0, 0, 255]);
        let w = settings.stroke_width.max(0.4);
        let diag = w * std::f32::consts::FRAC_1_SQRT_2;
        for (ox, oy) in [
            (w, 0.0),
            (-w, 0.0),
            (0.0, w),
            (0.0, -w),
            (diag, diag),
            (-diag, diag),
            (diag, -diag),
            (-diag, -diag),
        ] {
            stack = stack.child(
                div()
                    .absolute()
                    .left(px(ox))
                    .top(px(oy))
                    .child(text_row(glyphs, Some(stroke_col), settings, size, played, unplayed, vertical)),
            );
        }
    }

    stack = stack.child(
        div()
            .absolute()
            .top_0()
            .left_0()
            .child(main_text_row(glyphs, settings, size, played, unplayed, vertical)),
    );
    stack.into_any_element()
}
const BAR_GAP: f32 = 3.0;

/// The two value bars are configured independently; this selects which
/// configuration the shared painter reads.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum BarKind {
    Progress,
    Volume,
}

/// One captured pointer-drag session on a value bar. While it is active the
/// same bar keeps receiving updates even when the pointer leaves its own
/// bounds (crosses the lyrics or the other bar), until the button is released.
#[derive(Clone, Copy)]
struct BarDrag {
    kind: BarKind,
    bounds: Bounds<Pixels>,
    vertical: bool,
}

/// Live state for an in-progress progress/volume drag. `live` is the current
/// pointer ratio and drives the bar's fill/thumb/wave every frame without
/// waiting for the throttled player commit; `pending` is the latest not-yet-
/// committed ratio, flushed on release. Seeking/setting volume on every
/// pointer move floods the player and repaints the whole overlay, so commits
/// are merged to ~10/s while dragging.
#[derive(Clone, Copy)]
struct DragLive {
    kind: BarKind,
    live: f32,
    pending: f32,
    last_committed: f32,
    last_at: Instant,
    committed: bool,
    released: bool,
    released_at: Option<Instant>,
}

fn bar_style_of(f: &FloatingSettings, kind: BarKind) -> FloatingBarStyle {
    match kind {
        BarKind::Progress => f.bar_style,
        BarKind::Volume => f.volume_style,
    }
}
fn bar_speed_of(f: &FloatingSettings, kind: BarKind) -> f32 {
    match kind {
        BarKind::Progress => f.bar_speed,
        BarKind::Volume => f.volume_speed,
    }
    .max(0.0)
}
fn bar_intensity_of(f: &FloatingSettings, kind: BarKind) -> f32 {
    match kind {
        BarKind::Progress => f.bar_intensity,
        BarKind::Volume => f.volume_intensity,
    }
    .max(0.0)
}
fn bar_mode_of(f: &FloatingSettings, kind: BarKind) -> FloatingBarColorMode {
    match kind {
        BarKind::Progress => f.bar_color_mode,
        BarKind::Volume => f.volume_color_mode,
    }
}
fn bar_custom_of<'a>(f: &'a FloatingSettings, kind: BarKind) -> &'a str {
    match kind {
        BarKind::Progress => &f.bar_custom_color,
        BarKind::Volume => &f.volume_custom_color,
    }
}
fn bar_script_of<'a>(f: &'a FloatingSettings, kind: BarKind) -> &'a str {
    match kind {
        BarKind::Progress => &f.bar_color_script,
        BarKind::Volume => &f.volume_color_script,
    }
}
fn bar_track_of(f: &FloatingSettings, kind: BarKind) -> (String, f32) {
    match kind {
        BarKind::Progress => (f.bar_track_color.clone(), f.bar_track_opacity),
        BarKind::Volume => (f.volume_track_color.clone(), f.volume_track_opacity),
    }
}
fn bar_params_of<'a>(f: &'a FloatingSettings, kind: BarKind) -> &'a std::collections::BTreeMap<String, f32> {
    match kind {
        BarKind::Progress => &f.bar_params,
        BarKind::Volume => &f.vol_params,
    }
}
fn bar_colors_of<'a>(
    f: &'a FloatingSettings,
    kind: BarKind,
) -> &'a std::collections::BTreeMap<String, String> {
    match kind {
        BarKind::Progress => &f.bar_colors,
        BarKind::Volume => &f.vol_colors,
    }
}

/// User-selected bar thickness in logical px. Every style honours the exact
/// value (no hidden per-style minimum that made the width field feel dead).
fn bar_thickness_for(f: &FloatingSettings, kind: BarKind) -> f32 {
    let base = match kind {
        BarKind::Progress => f.bar_thickness,
        BarKind::Volume => f.volume_thickness,
    };
    base.max(1.0)
}

/// Cross-axis size of the actual visual mark. Some styles have a natural
/// minimum (M3's 44 px tall handle, M2's 20 px thumb, the wave height plus line
/// thickness); the bar grows to fit instead of clipping the effect.
fn bar_inner_cross(f: &FloatingSettings, kind: BarKind) -> f32 {
    let base = bar_thickness_for(f, kind);
    let style = bar_style_of(f, kind);
    let pv = |k: &str| fp::pval(bar_params_of(f, kind), k);
    match style {
        FloatingBarStyle::Wave => {
            // The generic thickness is the master cross-axis size: 8 px (the
            // default) shows the reference 1:1; any other value scales the
            // whole wavy-slider composition up or down so the thickness field
            // always has a visible effect.
            let fit = (base / 16.0).max(0.05);
            let h = pv("wave.height").max(0.0);
            let a = pv("wave.ampTop").abs().max(pv("wave.ampBottom").abs()).max(1.0);
            let wave_total = pv("wave.thickness").max(0.5) + h * a;
            let ref_cross = wave_total
                .max(pv("wave.thumbH").max(1.0))
                .max(pv("wave.trackThickness").max(0.0))
                .max(pv("wave.stopSize").max(0.0))
                .max(4.0);
            (ref_cross * fit).max(1.0)
        }
        FloatingBarStyle::WaveM2 => {
            let fit = (base / 16.0).max(0.05);
            let h = pv("wavem2.height").max(0.0);
            let a = pv("wavem2.ampTop").abs().max(pv("wavem2.ampBottom").abs()).max(1.0);
            let wave_total = pv("wavem2.thickness").max(0.5) + h * a;
            let ref_cross = wave_total
                .max(pv("wavem2.thumbRadius").max(1.0) * 2.0)
                .max(pv("wavem2.trackThickness").max(0.0))
                .max(4.0);
            (ref_cross * fit).max(1.0)
        }
        FloatingBarStyle::Jelly => base.max(6.0),
        _ => base,
    }
}

/// Extra room reserved around the visual mark so thumb glow, ripple, neon
/// halo, aurora glow and bubbles are drawn completely and never clipped.
fn bar_pad_for(f: &FloatingSettings, kind: BarKind) -> f32 {
    let inner = bar_inner_cross(f, kind);
    let pv = |k: &str| fp::pval(bar_params_of(f, kind), k);
    match bar_style_of(f, kind) {
        FloatingBarStyle::Solid | FloatingBarStyle::Square | FloatingBarStyle::Mosaic => 1.5,
        FloatingBarStyle::Segments => 2.0,
        FloatingBarStyle::Jelly => 2.0,
        FloatingBarStyle::Wave => {
            // All geometry already fits inside the inner cross; only slope
            // torsion can enter the reserved padding, so keep the padding
            // tight (a giant pad would squeeze the lyric box).
            4.0 + pv("wave.twist").abs() * inner * 0.085
        }
        FloatingBarStyle::WaveM2 => {
            let fit = (bar_thickness_for(f, kind) / 16.0).max(0.05);
            let ripple = pv("wavem2.ripple").max(0.0) * fit;
            let elev = pv("wavem2.elevation").max(0.0) * fit;
            let ripple_pad = (ripple - inner * 0.5).max(0.0);
            4.0 + ripple_pad + elev * 2.0 + pv("wavem2.twist").abs() * inner * 0.085
        }
        FloatingBarStyle::Glow => (inner * 0.45).max(3.0),
        FloatingBarStyle::Bubbles => (inner * 0.70).max(4.0),
        FloatingBarStyle::Aurora => (inner * 0.65).max(4.0),
    }
}

/// Full cross-axis footprint of one bar (visual mark + effect padding).
fn bar_total_cross(f: &FloatingSettings, kind: BarKind) -> f32 {
    bar_inner_cross(f, kind) + 2.0 * bar_pad_for(f, kind)
}

fn bar_strip(f: &FloatingSettings) -> f32 {
    bar_total_cross(f, BarKind::Progress) + bar_total_cross(f, BarKind::Volume) + f.bar_gap.max(0.0)
}
/// 律动是否启用：开关打开且对应律动插件包已安装（所有律动样式都是插件）。
pub(crate) fn rhythm_active(f: &FloatingSettings) -> bool {
    f.rhythm_enabled && crate::style_pack::is_enabled(crate::style_pack::rhythm_pack_id(f.rhythm_style))
}
/// Height/width of the independent rhythm visualiser strip, including the
/// unified gap that separates it from the adjacent group.
fn rhythm_thickness(f: &FloatingSettings) -> f32 {
    if rhythm_active(f) {
        f.rhythm_height.max(4.0) + f.rhythm_gap.max(0.0)
    } else {
        0.0
    }
}
/// Everything reserved beside the toolbar for value bars + rhythm strip.
fn bars_total(f: &FloatingSettings) -> f32 {
    bar_strip(f) + f.toolbar_gap.max(0.0) + rhythm_thickness(f)
}

#[derive(Clone, Copy)]
struct ToolbarMetrics {
    btn: f32,
    per_line: usize,
    /// Height for a horizontal toolbar, width for a vertical toolbar.
    thickness: f32,
}

/// Adaptive toolbar metrics: normal 24 px buttons when there is room; when the
/// window is dragged very small the buttons shrink so all 13 icons stay
/// visible, while an oversized window keeps the normal 24 px size.
fn toolbar_metrics(f: &FloatingSettings, vertical: bool) -> ToolbarMetrics {
    const TOTAL: usize = 13;
    let strip = bars_total(f);
    if vertical {
        let max_w = (f.width - strip - 8.0).max(10.0);
        for per_line in [13usize, 7, 4, 3] {
            let cols = ((TOTAL + per_line - 1) / per_line) as f32;
            let btn_w = ((max_w - 8.0 - 3.0 * (cols - 1.0)) / cols).clamp(7.0, 24.0);
            let btn_h = ((f.height - 12.0 - 3.0 * (per_line as f32 - 1.0)) / per_line as f32)
                .clamp(7.0, 24.0);
            let btn = btn_w.min(btn_h);
            let thickness = cols * btn + 3.0 * (cols - 1.0) + 8.0;
            if thickness <= max_w + 0.5 || per_line == 3 {
                return ToolbarMetrics {
                    btn,
                    per_line,
                    thickness: thickness.min((f.width - strip).max(12.0)),
                };
            }
        }
    } else {
        let max_h = (f.height - strip - 6.0).max(10.0);
        for per_line in [13usize, 7, 4, 3] {
            let rows = ((TOTAL + per_line - 1) / per_line) as f32;
            let btn_w = ((f.width - 12.0 - 3.0 * (per_line as f32 - 1.0)) / per_line as f32)
                .clamp(7.0, 24.0);
            let btn_h = ((max_h - 8.0 - 3.0 * (rows - 1.0)) / rows).clamp(7.0, 24.0);
            let btn = btn_w.min(btn_h);
            let thickness = rows * btn + 3.0 * (rows - 1.0) + 8.0;
            if thickness <= max_h + 0.5 || per_line == 3 {
                return ToolbarMetrics {
                    btn,
                    per_line,
                    thickness: thickness.min((f.height - strip).max(12.0)),
                };
            }
        }
    }
    ToolbarMetrics {
        btn: 24.0,
        per_line: 12,
        thickness: 34.0,
    }
}

fn visible_lyric_texts(snapshot: &jiyin_player::Snapshot, f: &FloatingSettings) -> Vec<(String, Option<String>)> {
    let lines = snapshot.lyrics.as_ref().map(|l| l.as_slice()).unwrap_or(&[]);
    let pos = Duration::from_millis(pos_ms_for(snapshot, f));
    let current = jiyin_lyrics::index(lines, pos);
    let want = f.lines.clamp(1, 6) as usize;
    let mut out: Vec<(String, Option<String>)> = Vec::with_capacity(want);
    if lines.is_empty() {
        out.push(("在 jiyin 中播放歌曲即可显示桌面歌词".to_string(), None));
        return out;
    }
    let all: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(_, l)| !l.text.trim().is_empty())
        .map(|(i, _)| i)
        .collect();
    if all.is_empty() {
        out.push(("♪".to_string(), None));
        return out;
    }
    let active_space = if current < 0 {
        0
    } else {
        all.iter()
            .position(|i| *i >= current as usize)
            .unwrap_or(all.len().saturating_sub(1))
    };
    let page_start = if f.lyric_page_turn {
        (active_space / want.max(1)) * want.max(1)
    } else {
        active_space
    };
    for scan in all.into_iter().skip(page_start).take(want) {
        let tr = if f.show_translation && !lines[scan].translation.trim().is_empty() {
            Some(lines[scan].translation.trim().to_string())
        } else {
            None
        };
        out.push((lines[scan].text.trim().to_string(), tr));
    }
    out
}

/// Tight size for the current lyrics: text width/height + configured padding +
/// the fit margin + reserved toolbar and bars bands. Used when `auto_size` is
/// on; a manual corner drag switches to a custom size instead.
fn floating_shadow_extent(f: &FloatingSettings) -> f32 {
    let mut e = 0.0_f32;
    let fs = f.font_size.max(6.0);
    if f.shadow && f.shadow_opacity > 0.0 {
        e = e.max(f.shadow_distance_px(fs).max(0.0) + f.shadow_blur.max(0.0) * 0.5);
        let sc = f.shadow_size.max(1.0);
        e = e.max((sc - 1.0) * fs * 0.6);
    }
    if f.text_stroke {
        e = e.max(f.stroke_width.max(0.0));
    }
    e.ceil().max(0.0)
}

fn desired_floating_size(snapshot: &jiyin_player::Snapshot, f: &FloatingSettings) -> (f32, f32) {
    let vertical = f.orientation == FloatingOrientation::Vertical;
    let texts = visible_lyric_texts(snapshot, f);
    let scale = if snapshot.lyrics.as_ref().map(|l| l.is_empty()).unwrap_or(true) { 0.62 } else { 1.0 };
    let size = (f.font_size * scale).max(8.0);
    let spacing = f.letter_spacing_px(size).max(0.0);
    let gap = f.line_spacing_px(size).max(0.0);
    let padx = f.padding_x;
    let pady = f.padding_y;
    let fm = f.fit_margin.max(0.0);
    // 阴影/描边会超出文字本身的盒子：窗口自动尺寸必须把这段外扩算进去，
    // 否则最后一行向下的阴影会正好被窗口底边裁掉（概率取决于行数/字号）。
    let shadow_ext = floating_shadow_extent(f);
    let fm = fm + shadow_ext;
    let mut tmp = f.clone();
    if vertical {
        let cols = texts.len().max(1) as f32;
        let max_chars = texts
            .iter()
            .map(|(t, _)| t.chars().count().max(1))
            .max()
            .unwrap_or(1) as f32;
        // Vertical columns are exactly one glyph wide plus real spacing; the
        // static box leaves only the configured fit margin around them.
        let content_w = cols * size * 1.08 + (cols - 1.0) * gap + 2.0 * padx + 2.0 * fm + 2.0;
        // 竖排译文是并排的一列（约 0.5 倍字号），与主列同高但并排加宽；
        // 长译文也可能比主列更高，所以列宽与列高都要把它算进去。
        let trans_tsize = (size * 0.5).max(8.0);
        let max_trans_chars = texts
            .iter()
            .filter_map(|(_, tr)| tr.as_ref())
            .map(|tr| tr.chars().filter(|c| !c.is_whitespace()).count().max(1) as f32)
            .fold(0.0_f32, f32::max);
        let has_trans = max_trans_chars > 0.0;
        let main_h = max_chars * size * 1.12 + (max_chars - 1.0) * spacing;
        let trans_h = if has_trans {
            max_trans_chars * trans_tsize * 1.12 + (max_trans_chars - 1.0) * spacing
        } else {
            0.0
        };
        let content_w = cols * size * 1.12
            + (cols - 1.0) * gap
            + if has_trans { (trans_tsize * 1.12 + 3.0) } else { 0.0 }
            + 2.0 * padx
            + 2.0 * fm
            + 4.0;
        let content_h = main_h.max(trans_h) + 2.0 * pady + 2.0 * fm + 4.0;
        tmp.width = content_w;
        tmp.height = content_h;
        let m = toolbar_metrics(&tmp, true);
        // Window hugs the lyric box left after reserving the always-present
        // rhythm band (it occupies the toolbar slot while the toolbar hides).
        ((content_w + if rhythm_active(f) { m.thickness.max(f.rhythm_height.clamp(8.0, 56.0)) } else { 0.0 }).max(80.0), content_h.max(46.0))
    } else {
        let mut max_w = 0.0_f32;
        let mut total_h = 0.0_f32;
        for (t, tr) in &texts {
            let units = advance_units(t).max(1.0);
            let n = t.chars().count().max(1) as f32;
            let w = units * size + spacing * (n - 1.0);
            max_w = max_w.max(w);
            total_h += size * 1.2;
            if let Some(tr) = tr {
                let tu = advance_units(tr).max(1.0);
                max_w = max_w.max(tu * size * 0.55);
                total_h += size * 0.6 + 2.0;
            }
        }
        total_h += gap * (texts.len().max(1) as f32 - 1.0);
        let content_w = max_w + 2.0 * padx + 2.0 * fm + 4.0;
        let content_h = total_h + 2.0 * pady + 2.0 * fm + 4.0;
        tmp.width = content_w;
        tmp.height = content_h;
        let m = toolbar_metrics(&tmp, false);
        (content_w.max(80.0), (content_h + if rhythm_active(f) { m.thickness.max(f.rhythm_height.clamp(8.0, 56.0)) } else { 0.0 }).max(46.0))
    }
}

fn hsv_rgb(h: f32, s: f32, v: f32) -> (u8, u8, u8) {
    let h = h.rem_euclid(360.0) / 60.0;
    let c = v * s;
    let x = c * (1.0 - ((h % 2.0) - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match h as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    (
        ((r + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((g + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((b + m) * 255.0).round().clamp(0.0, 255.0) as u8,
    )
}

fn beat_pulse(pos_ms: u64, playing: bool) -> f32 {
    if !playing {
        return 0.0;
    }
    let phase = (pos_ms % 500) as f32 / 500.0;
    (1.0 - phase).powf(2.2)
}

/// Rgb -> Hsla (GPUI keeps hue in degrees 0..360).
fn rgb_hsla(r: u8, g: u8, b: u8, a: f32) -> Hsla {
    let (rf, gf, bf) = (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
    let max = rf.max(gf).max(bf);
    let min = rf.min(gf).min(bf);
    let l = (max + min) / 2.0;
    let d = max - min;
    let s = if d.abs() < 1e-5 { 0.0 } else { d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-4) };
    let h = if d.abs() < 1e-5 {
        0.0
    } else if (max - rf).abs() < 1e-5 {
        60.0 * (((gf - bf) / d).rem_euclid(6.0))
    } else if (max - gf).abs() < 1e-5 {
        60.0 * ((bf - rf) / d + 2.0)
    } else {
        60.0 * ((rf - gf) / d + 4.0)
    };
    // gpui-fast stores Hsla::h as 0..1; callers work in 0..360 degrees.
    Hsla { h: (h / 360.0).rem_euclid(1.0), s: s.clamp(0.0, 1.0), l: l.clamp(0.0, 1.0), a }
}

/// Parse a user gradient script: comma-separated `position:#RRGGBB` stops.
/// Positions are 0..1; unsorted or partial scripts are accepted.
fn parse_gradient_script(script: &str) -> Vec<(f32, [u8; 3])> {
    let mut stops: Vec<(f32, [u8; 3])> = Vec::new();
    for part in script.split([',', ';', '\n']) {
        let Some((pos, hex)) = part.split_once(':') else { continue };
        let Ok(p) = pos.trim().parse::<f32>() else { continue };
        if let Some([r, g, b, _]) = parse_hex_rgba(hex.trim()) {
            stops.push((p.clamp(0.0, 1.0), [r, g, b]));
        }
    }
    if stops.is_empty() {
        stops.push((0.0, [255, 255, 255]));
        stops.push((1.0, [255, 255, 255]));
    }
    stops.sort_by(|a, b| a.0.total_cmp(&b.0));
    stops
}

fn script_color(script: &str, t: f32, alpha: f32) -> Hsla {
    let stops = parse_gradient_script(script);
    let t = t.rem_euclid(1.0);
    if t <= stops[0].0 {
        let [r, g, b] = stops[0].1;
        return rgb_hsla(r, g, b, alpha);
    }
    let last = stops[stops.len() - 1];
    if t >= last.0 {
        let [r, g, b] = last.1;
        return rgb_hsla(r, g, b, alpha);
    }
    for w in stops.windows(2) {
        let (p0, c0) = w[0];
        let (p1, c1) = w[1];
        if t >= p0 && t <= p1 {
            let k = if (p1 - p0).abs() < 1e-5 { 0.0 } else { (t - p0) / (p1 - p0) };
            let mix = |a: u8, b: u8| -> u8 { (a as f32 + (b as f32 - a as f32) * k).round().clamp(0.0, 255.0) as u8 };
            return rgb_hsla(mix(c0[0], c1[0]), mix(c0[1], c1[1]), mix(c0[2], c1[2]), alpha);
        }
    }
    let [r, g, b] = last.1;
    rgb_hsla(r, g, b, alpha)
}

/// Colour of one slice of a bar or rhythm strip. `phase` is 0..1 along the
/// bar, `time` drives flowing modes. Animation is purely decorative.
#[allow(clippy::too_many_arguments)]
fn styled_color_full(
    f: &FloatingSettings,
    fg: Hsla,
    unplayed: Hsla,
    mode: FloatingBarColorMode,
    phase: f32,
    time: f32,
    energy: f32,
    accent: bool,
    custom_hex: &str,
    script: &str,
    _hue_shift: f32,
    speed: f32,
) -> Hsla {
    let speed = speed.max(0.0);
    let alpha = if accent { 0.98 } else { 0.80 };
    let flow = |phase: f32, animate: bool| -> Hsla {
        let t = if animate { time * speed.max(0.0) } else { 0.0 };
        let base_h = (f.flow_hue + f.flow_pos) / 360.0;
        let temporal_h = if animate { t * f.flow_hue_speed / 360.0 } else { 0.0 };
        let h = (base_h + phase.clamp(0.0, 1.0) * f.flow_spread + temporal_h).rem_euclid(1.0);
        let sat0 = f.flow_sat / 100.0;
        let light0 = f.flow_light / 100.0;
        let (sat, light) = if animate {
            // Saturation / lightness travel around the base value at the
            // configured per-second speeds (never clamped to a small ceiling).
            let sp = t * f.flow_sat_speed / 100.0 * std::f32::consts::TAU;
            let lp = t * f.flow_light_speed / 100.0 * std::f32::consts::TAU;
            (
                (sat0 + 0.28 * sp.sin()).clamp(0.0, 1.0),
                (light0 + 0.22 * lp.sin() + 0.05 * (sp * 0.7).cos()).clamp(0.06, 0.985),
            )
        } else {
            (sat0.clamp(0.0, 1.0), light0.clamp(0.04, 0.985))
        };
        Hsla { h, s: sat, l: light, a: alpha }
    };
    match mode {
        FloatingBarColorMode::Rainbow => flow(phase, true),
        FloatingBarColorMode::Gradient => flow(phase, false),
        FloatingBarColorMode::FollowText => Hsla { a: alpha, ..fg },
        FloatingBarColorMode::Unplayed => Hsla { a: alpha, ..unplayed },
        FloatingBarColorMode::Custom => {
            let [r, g, b, a] = parse_hex_rgba(custom_hex).unwrap_or([255, 255, 255, 255]);
            let base = rgb_hsla(r, g, b, 1.0);
            Hsla {
                h: base.h,
                s: base.s.max(0.25),
                l: (base.l + 0.05 * (phase * 8.0 + time * 2.0 * speed.max(1.0)).sin() * energy).clamp(0.12, 0.95),
                a: (a as f32 / 255.0) * if accent { 0.98 } else { 0.88 },
            }
        }
        // A static colour gradient: the hue spreads along the whole bar but
        // never moves over time.
        FloatingBarColorMode::Script => script_color(script, phase, alpha),
    }
}

fn styled_color(
    f: &FloatingSettings,
    fg: Hsla,
    mode: FloatingBarColorMode,
    phase_deg: f32,
    time: f32,
    energy: f32,
    accent: bool,
) -> Hsla {
    styled_color_full(
        f,
        fg,
        fg,
        mode,
        (phase_deg / 360.0).rem_euclid(1.0),
        time,
        energy,
        accent,
        &f.bar_custom_color,
        &f.bar_color_script,
        0.0,
        f.bar_speed,
    )
}
fn shade(c: Hsla, dl: f32, da: f32) -> Hsla {
    Hsla {
        l: (c.l + dl).clamp(0.02, 0.98),
        a: (c.a * da).clamp(0.0, 1.0),
        ..c
    }
}

/// Pixel rect inside `area` for a slice: `s` runs along the value axis
/// (always from the shared start: left -> right, or bottom -> top), `c`
/// runs across the thickness (top -> bottom, or left -> right).
fn axis_rect(
    area: Bounds<Pixels>,
    vertical: bool,
    s0: f32,
    s1: f32,
    c0: f32,
    c1: f32,
) -> Bounds<Pixels> {
    let ox = f32::from(area.origin.x);
    let oy = f32::from(area.origin.y);
    let w = f32::from(area.size.width);
    let h = f32::from(area.size.height);
    let (s0, s1) = (s0.clamp(0.0, 1.0), s1.clamp(0.0, 1.0));
    let (c0, c1) = (c0.clamp(0.0, 1.0), c1.clamp(0.0, 1.0));
    if vertical {
        let y0 = oy + h - s1 * h;
        let y1 = oy + h - s0 * h;
        Bounds::new(
            point(px(ox + c0 * w), px(y0)),
            size(px(((c1 - c0) * w).max(0.6)), px((y1 - y0 + 0.4).max(0.6))),
        )
    } else {
        Bounds::new(
            point(px(ox + s0 * w), px(oy + c0 * h)),
            size(px(((s1 - s0) * w + 0.4).max(0.6)), px(((c1 - c0) * h).max(0.6))),
        )
    }
}

/// Approximate a round blob by stacked slabs, cheap enough for the overlay.
fn paint_disc(
    window: &mut Window,
    area: Bounds<Pixels>,
    vertical: bool,
    center_s: f32,
    center_c: f32,
    r: f32,
    color: Hsla,
) {
    let r = r.clamp(0.01, 0.5);
    let slabs = 7;
    for i in 0..slabs {
        let d = -r + 2.0 * r * (i as f32 + 0.5) / slabs as f32;
        let half = (r * r - d * d).max(0.0).sqrt();
        let c0 = center_c + d - r / slabs as f32 * 0.98;
        let c1 = center_c + d + r / slabs as f32 * 0.98;
        let b = axis_rect(area, vertical, center_s - half, center_s + half, c0, c1);
        window.paint_quad(fill(b, color));
    }
}

fn paint_circle_px(window: &mut Window, cx: f32, cy: f32, r: f32, col: Hsla) {
    if r <= 0.3 || col.a <= 0.002 {
        return;
    }
    // 解析圆角 1:1 正方形 = 严格对称、抗锯齿的正圆（替代多边形近似）。
    window.paint_quad(
        fill(
            Bounds::new(point(px(cx - r), px(cy - r)), size(px(r * 2.0), px(r * 2.0))),
            col,
        )
        .corner_radii(Corners::all(px(r))),
    );
}

/// A rounded pill along the value axis: centre rect plus two pixel round caps.
fn paint_pill(
    window: &mut Window,
    area: Bounds<Pixels>,
    vertical: bool,
    s0: f32,
    s1: f32,
    c0: f32,
    c1: f32,
    col: Hsla,
) {
    let ox = f32::from(area.origin.x);
    let oy = f32::from(area.origin.y);
    let w = f32::from(area.size.width);
    let h = f32::from(area.size.height);
    let (s0, s1) = (s0.clamp(0.0, 1.0), s1.clamp(0.0, 1.0));
    if s1 <= s0 + 0.0005 {
        return;
    }
    let (along_len, cross_len, along_origin, cross_origin) = if vertical {
        (h, w, oy + h, ox)
    } else {
        (w, h, ox, oy)
    };
    let (p0, p1) = if vertical {
        (along_origin - s1 * along_len, along_origin - s0 * along_len)
    } else {
        (along_origin + s0 * along_len, along_origin + s1 * along_len)
    };
    let cross_px0 = cross_origin + c0 * cross_len;
    let cross_px1 = cross_origin + c1 * cross_len;
    let r = ((cross_px1 - cross_px0) * 0.5).min((p1 - p0) * 0.5);
    if r <= 0.3 {
        return;
    }
    // 整条胶囊用一次 GPU 解析圆角矩形绘制：两端共用同一条对称的 SDF 抗锯齿
    // 公式，不再用"中心矩形 + 多边形圆帽"拼接，左右/上下圆角严格一致。
    let (x0, y0, x1, y1) = if vertical {
        (cross_px0, p0, cross_px1, p1)
    } else {
        (p0, cross_px0, p1, cross_px1)
    };
    window.paint_quad(
        fill(Bounds::new(point(px(x0), px(y0)), size(px(x1 - x0), px(y1 - y0))), col)
            .corner_radii(Corners::all(px(r))),
    );
}

// ── helpers shared by the rhythm strip and the wavy slider ──

/// Point inside `area` for slice coordinates: `s` runs along the long axis
/// (vertical: bottom → top, horizontal: left → right), `c` runs across it
/// (vertical: left → right, horizontal: top → bottom).
fn sc_point(area: Bounds<Pixels>, vertical: bool, s: f32, c: f32) -> (f32, f32) {
    let ox = f32::from(area.origin.x);
    let oy = f32::from(area.origin.y);
    let w = f32::from(area.size.width);
    let h = f32::from(area.size.height);
    if vertical {
        (ox + c * w, oy + h - s * h)
    } else {
        (ox + s * w, oy + c * h)
    }
}

/// Filled polygon from a list of pixel points.
fn paint_poly(window: &mut Window, pts: &[(f32, f32)], col: Hsla) {
    if pts.len() < 3 || col.a <= 0.002 {
        return;
    }
    let mut path = PathBuilder::fill();
    let pixels: Vec<Point<Pixels>> = pts.iter().map(|(x, y)| point(px(*x), px(*y))).collect();
    path.add_polygon(&pixels, true);
    if let Ok(path) = path.build() {
        window.paint_path(path, col);
    }
}

/// A rounded bar lying across the strip at frequency position `s`: it spans
/// `c0..c1` along the cross axis and is `thick_px` wide along the frequency
/// axis. Both ends are round caps.
#[allow(clippy::too_many_arguments)]
fn paint_cbar(
    window: &mut Window,
    area: Bounds<Pixels>,
    vertical: bool,
    s: f32,
    thick_px: f32,
    c0: f32,
    c1: f32,
    col: Hsla,
) {
    paint_cbar_r(window, area, vertical, s, thick_px, c0, c1, 1.0, col);
}

/// Same as [`paint_cbar`] with adjustable corner roundness `r01` (0 = square
/// block, 1 = round caps). Used by the spectrum bars and bead-chain stems.
#[allow(clippy::too_many_arguments)]
fn paint_cbar_r(
    window: &mut Window,
    area: Bounds<Pixels>,
    vertical: bool,
    s: f32,
    thick_px: f32,
    c0: f32,
    c1: f32,
    r01: f32,
    col: Hsla,
) {
    if col.a <= 0.002 || c1 <= c0 || thick_px <= 0.05 {
        return;
    }
    let along = if vertical {
        f32::from(area.size.height)
    } else {
        f32::from(area.size.width)
    }
    .max(1.0);
    let half_s = (thick_px * 0.5 / along).max(0.0004);
    paint_round_slice(
        window,
        area,
        vertical,
        (s - half_s).clamp(0.0, 1.0),
        (s + half_s).clamp(0.0, 1.0),
        c0.clamp(0.0, 1.0),
        c1.clamp(0.0, 1.0),
        r01.clamp(0.0, 1.0),
        col,
    );
}

// ── jelly palette derivation ──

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
    [
        (r + m).clamp(0.0, 1.0),
        (g + m).clamp(0.0, 1.0),
        (b + m).clamp(0.0, 1.0),
    ]
}

/// Turns a hue into the reference's three-stop gel palette: a lighter base at
/// the top of the virtual bar, a deep base at the bottom, and a soft warm
/// waterline glow.
fn jelly_from_hsl(h: f32, s: f32, l: f32) -> JellyColors {
    JellyColors {
        top: hsl_to_rgb(h, (s * 0.95).min(1.0), (l * 0.74).clamp(0.20, 0.43)),
        bottom: hsl_to_rgb((h + 0.015).rem_euclid(1.0), (s * 0.98).min(1.0), (l * 0.46).clamp(0.08, 0.24)),
        glow: hsl_to_rgb((h + 0.035).rem_euclid(1.0), (s * 0.50).min(0.55), 0.82),
    }
}

/// Chooses the jelly liquid palette from a bar colour configuration. A neutral
/// lyric colour (and the default white scheme) falls back to the reference's
/// Molten Amber so the default look matches the web component 1:1.
#[allow(clippy::too_many_arguments)]
fn jelly_palette(
    f: &FloatingSettings,
    fg: Hsla,
    unplayed: Hsla,
    mode: FloatingBarColorMode,
    custom_hex: &str,
    script: &str,
    time: f32,
    speed: f32,
    pulse: f32,
) -> JellyColors {
    let base = match mode {
        FloatingBarColorMode::FollowText => fg,
        FloatingBarColorMode::Unplayed => unplayed,
        FloatingBarColorMode::Custom => color(custom_hex, 1.0, [255, 255, 255, 255]),
        FloatingBarColorMode::Script => styled_color_full(
            f,
            fg,
            unplayed,
            mode,
            0.22,
            time,
            pulse,
            true,
            custom_hex,
            script,
            0.0,
            speed,
        ),
        FloatingBarColorMode::Rainbow | FloatingBarColorMode::Gradient => {
            let c = styled_color_full(
                f,
                fg,
                unplayed,
                mode,
                if mode == FloatingBarColorMode::Gradient { 0.5 } else { 0.0 },
                time,
                pulse,
                true,
                custom_hex,
                script,
                0.0,
                speed,
            );
            let pastel_s = (f.flow_sat / 100.0).clamp(0.35, 0.95);
            let pastel_l = (f.flow_light / 100.0).clamp(0.42, 0.62);
            return jelly_from_hsl(c.h, pastel_s, if mode == FloatingBarColorMode::Rainbow { 0.58 } else { pastel_l });
        }
    };
    if base.s < 0.10 {
        if mode == FloatingBarColorMode::Unplayed {
            JellyColors::SILVER
        } else {
            JellyColors::AMBER
        }
    } else {
        jelly_from_hsl(base.h, base.s, base.l.max(0.42))
    }
}

/// Rounded rectangle in pixel coordinates (r = corner radius in px).
#[allow(clippy::too_many_arguments)]
fn paint_round_box_px(window: &mut Window, x0: f32, y0: f32, x1: f32, y1: f32, r: f32, col: Hsla) {
    if col.a <= 0.002 || x1 <= x0 + 0.05 || y1 <= y0 + 0.05 {
        return;
    }
    let r = r.clamp(0.0, ((x1 - x0) * 0.5).min((y1 - y0) * 0.5));
    // 单次 GPU 解析圆角矩形：四个角由同一条 SDF 公式绘制，严格对称且抗锯齿。
    window.paint_quad(
        fill(Bounds::new(point(px(x0), px(y0)), size(px(x1 - x0), px(y1 - y0))), col)
            .corner_radii(Corners::all(px(r))),
    );
}

/// Rounded slice in axis coordinates: `s0..s1` along the value axis,
/// `c0..c1` across it, `r01` = corner radius as a fraction of the half
/// smaller dimension (1.0 = fully rounded pill).
#[allow(clippy::too_many_arguments)]
fn paint_round_slice(
    window: &mut Window,
    area: Bounds<Pixels>,
    vertical: bool,
    s0: f32,
    s1: f32,
    c0: f32,
    c1: f32,
    r01: f32,
    col: Hsla,
) {
    let (s0, s1) = (s0.clamp(0.0, 1.0), s1.clamp(0.0, 1.0));
    if col.a <= 0.002 || s1 <= s0 + 0.00005 || c1 <= c0 {
        return;
    }
    let (ax, ay) = sc_point(area, vertical, s0, c0);
    let (bx, by) = sc_point(area, vertical, s1, c1);
    let (x0, x1) = (ax.min(bx), ax.max(bx));
    let (y0, y1) = (ay.min(by), ay.max(by));
    let half_min = ((x1 - x0).min(y1 - y0)) * 0.5;
    let r = r01.clamp(0.0, 1.0) * half_min;
    if r >= half_min - 0.05 {
        // Fully rounded pill: centre rectangle plus two round caps centred on
        // the cross axis. This stays symmetric even for very thin bars where
        // stitching four corner circles can look skewed at the ends.
        paint_pill(window, area, vertical, s0, s1, c0, c1, col);
        return;
    }
    paint_round_box_px(window, x0, y0, x1, y1, r, col);
}

/// Gradient-filled rounded bar with a mathematically correct outer rounded
/// silhouette. Each 1–2 px slab along the value axis is clipped to the
/// rounded-rectangle cross-section at that position, so the start/end caps
/// keep the full pill radius instead of degenerating to per-chunk corners.
#[allow(clippy::too_many_arguments)]
fn paint_round_gradient_slice(
    window: &mut Window,
    area: Bounds<Pixels>,
    vertical: bool,
    s0: f32,
    s1: f32,
    r01: f32,
    mut color: impl FnMut(f32) -> Hsla,
) {
    let (s0, s1) = (s0.clamp(0.0, 1.0), s1.clamp(0.0, 1.0));
    if s1 <= s0 + 0.00005 {
        return;
    }
    let (ax, ay) = sc_point(area, vertical, s0, 0.0);
    let (bx, by) = sc_point(area, vertical, s1, 1.0);
    let (x0, x1) = (ax.min(bx), ax.max(bx));
    let (y0, y1) = (ay.min(by), ay.max(by));
    let lx = x1 - x0;
    let ly = y1 - y0;
    if lx <= 0.05 || ly <= 0.05 {
        return;
    }
    let axis_len = if vertical { ly } else { lx };
    let r = r01.clamp(0.0, 1.0) * 0.5 * lx.min(ly);
    let mut steps = ((axis_len / 2.0).ceil() as usize).clamp(8, 360);
    // 偶数步长保证采样网格关于中点镜像对称 → 两端圆角完全一致。
    if steps % 2 == 1 {
        steps += 1;
    }
    // 圆弧到端点的横向内缩：距端点 d 处的半弦长为 sqrt(r² - (r-d)²)。
    let inset_at = |t: f32| -> f32 {
        if r <= 0.35 {
            return 0.0;
        }
        let d = (t.min(1.0 - t) * axis_len).min(r);
        let inner = (r - d).max(0.0);
        r - (r * r - inner * inner).max(0.0).sqrt()
    };
    for i in 0..steps {
        let t0 = i as f32 / steps as f32;
        // 相邻梯形沿轴重叠约 0.35px，避免抗锯齿边缘出现细缝。
        let t1 = ((i + 1) as f32 / steps as f32 + 0.35 / axis_len.max(1.0)).min(1.0);
        let tm = (t0 + t1) * 0.5;
        let col = color(tm);
        if col.a <= 0.002 {
            continue;
        }
        let i0 = inset_at(t0);
        let i1 = inset_at(t1);
        if vertical {
            let ya = y1 - ly * t0;
            let yb = y1 - ly * t1;
            // 以两端各自的弦宽构成梯形：弧线连续，不再逐格跳变。
            paint_poly(
                window,
                &[
                    (x0 + i0, ya),
                    (x0 + i1, yb),
                    (x1 - i1, yb),
                    (x1 - i0, ya),
                ],
                col,
            );
        } else {
            let xa = x0 + lx * t0;
            let xb = x0 + lx * t1;
            paint_poly(
                window,
                &[
                    (xa, y0 + i0),
                    (xb, y0 + i1),
                    (xb, y1 - i1),
                    (xa, y1 - i0),
                ],
                col,
            );
        }
    }
}

/// A thick straight segment with round caps in pixel coordinates.
fn paint_line_px(window: &mut Window, x0: f32, y0: f32, x1: f32, y1: f32, w: f32, col: Hsla) {
    if col.a <= 0.002 || w <= 0.05 {
        return;
    }
    let dx = x1 - x0;
    let dy = y1 - y0;
    let len = (dx * dx + dy * dy).sqrt();
    let r = w * 0.5;
    if len < 0.05 {
        paint_circle_px(window, x0, y0, r, col);
        return;
    }
    let nx = -dy / len * r;
    let ny = dx / len * r;
    paint_poly(
        window,
        &[(x0 + nx, y0 + ny), (x1 + nx, y1 + ny), (x1 - nx, y1 - ny), (x0 - nx, y0 - ny)],
        col,
    );
    paint_circle_px(window, x0, y0, r, col);
    paint_circle_px(window, x1, y1, r, col);
}

/// A polyline stroked with a fixed width and round caps/joins. Mirrors the
/// reference wavy slider, which draws its active centerline with a
/// `Stroke(round join, round cap)` path instead of a per-segment filled
/// ribbon — one outline per wave, so there are no seams between segments.
fn paint_stroke_polyline(window: &mut Window, pts: &[(f32, f32)], width: f32, col: Hsla) {
    if col.a <= 0.002 || width <= 0.05 || pts.len() < 2 {
        return;
    }
    let mut pb = PathBuilder::stroke(px(width));
    if let PathStyle::Stroke(ref mut opts) = pb.style {
        opts.line_cap = LineCap::Round;
        opts.line_join = LineJoin::Round;
    }
    pb.move_to(point(px(pts[0].0), px(pts[0].1)));
    for p in &pts[1..] {
        pb.line_to(point(px(p.0), px(p.1)));
    }
    if let Ok(path) = pb.build() {
        window.paint_path(path, col);
    }
}

/// Configurable thumb shapes for the wavy sliders.
/// `kind`: 0 Pill, 1 Circle, 2 Square, 3 Triangle, 4 Diamond.
/// `along_px` is the extent along the value axis, `across_px` across it;
/// the shape is rotated automatically for vertical sliders.
#[allow(clippy::too_many_arguments)]
fn paint_thumb_shape(
    window: &mut Window,
    tx: f32,
    ty: f32,
    vertical: bool,
    along_px: f32,
    across_px: f32,
    kind: i32,
    col: Hsla,
) {
    if col.a <= 0.002 {
        return;
    }
    let along = along_px.max(0.5);
    let across = across_px.max(0.5);
    match kind {
        0 => {
            // Pill / capsule: M3's narrow vertical handle is along=thumbW, across=thumbH.
            let hx = if vertical { across } else { along } * 0.5;
            let hy = if vertical { along } else { across } * 0.5;
            let x0 = tx - hx;
            let y0 = ty - hy;
            paint_round_box_px(window, x0, y0, x0 + hx * 2.0, y0 + hy * 2.0, hx.min(hy), col);
        }
        1 => {
            let r = across.max(along) * 0.5;
            paint_circle_px(window, tx, ty, r, col);
        }
        2 => {
            let half = across.max(along) * 0.5;
            window.paint_quad(fill(
                Bounds::new(point(px(tx - half), px(ty - half)), size(px(half * 2.0), px(half * 2.0))),
                col,
            ));
        }
        3 => {
            // Triangle pointing along the growing direction (+s: right / up).
            let dir = if vertical { (0.0, -1.0) } else { (1.0, 0.0) };
            let perp = if vertical { (1.0, 0.0) } else { (0.0, 1.0) };
            let r = across.max(along) * 0.58;
            let tip = (tx + dir.0 * r, ty + dir.1 * r);
            let b1 = (tx - dir.0 * r * 0.62 + perp.0 * r * 0.86, ty - dir.1 * r * 0.62 + perp.1 * r * 0.86);
            let b2 = (tx - dir.0 * r * 0.62 - perp.0 * r * 0.86, ty - dir.1 * r * 0.62 - perp.1 * r * 0.86);
            paint_poly(window, &[tip, b1, b2], col);
        }
        _ => {
            let dir = if vertical { (0.0, -1.0) } else { (1.0, 0.0) };
            let perp = if vertical { (1.0, 0.0) } else { (0.0, 1.0) };
            let r = across.max(along) * 0.56;
            let p0 = (tx + dir.0 * r, ty + dir.1 * r);
            let p1 = (tx + perp.0 * r * 0.82, ty + perp.1 * r * 0.82);
            let p2 = (tx - dir.0 * r, ty - dir.1 * r);
            let p3 = (tx - perp.0 * r * 0.82, ty - perp.1 * r * 0.82);
            paint_poly(window, &[p0, p1, p2, p3], col);
        }
    }
    let rr = across.max(along) * 0.5;
    // 高光只给圆形 / 方形等"胖"滑块；M3 的细长条滑块宽高比悬殊，
    // 画出界的高光点会让它在拖动时看起来忽粗忽细，故只在够宽时才画。
    if kind == 1 && along.min(across) >= 12.0 && rr > 3.5 {
        paint_circle_px(window, tx - rr * 0.26, ty - rr * 0.30, rr * 0.24, Hsla { h: 0.0, s: 0.0, l: 1.0, a: 0.34 });
    }
}

/// Paints a smooth ribbon following `c_at(x_px)` across `s0..s1` (s in 0..1).
/// Used by the luminous-flow style: cheap quad strip, no textures.
fn paint_wave_ribbon<F: Fn(f32) -> f32>(
    window: &mut Window,
    area: Bounds<Pixels>,
    vertical: bool,
    s0: f32,
    s1: f32,
    c_at: &F,
    half_c: f32,
    col: Hsla,
) {
    if col.a <= 0.003 || s1 <= s0 + 0.0005 || half_c <= 0.01 {
        return;
    }
    let span = if vertical {
        f32::from(area.size.height)
    } else {
        f32::from(area.size.width)
    };
    let cross = if vertical {
        f32::from(area.size.width)
    } else {
        f32::from(area.size.height)
    };
    let x0 = s0 * span;
    let x1 = s1 * span;
    // Round the two ribbon ends: the quad strip runs between the cap centres
    // and each cap is a circle centred one radius inside the span, so the
    // outer edge of the ribbon lands exactly on s0 / s1.
    let cap_px = half_c.min((x1 - x0) * 0.5).max(0.0);
    let bx0 = x0 + cap_px;
    let bx1 = x1 - cap_px;
    let half_c = half_c / cross.max(1.0);
    if bx1 > bx0 + 0.05 {
        let steps = (((bx1 - bx0) / 3.0).ceil() as usize).clamp(2, 220);
        for i in 1..=steps {
            let k0 = (i - 1) as f32 / steps as f32;
            let k1 = i as f32 / steps as f32;
            let xa = bx0 + (bx1 - bx0) * k0;
            let xb = bx0 + (bx1 - bx0) * k1;
            let ca = c_at(xa).clamp(half_c, 1.0 - half_c);
            let cb = c_at(xb).clamp(half_c, 1.0 - half_c);
            let sa = xa / span;
            let sb = (xb + 0.12) / span;
            let pts = [
                sc_point(area, vertical, sa, ca - half_c),
                sc_point(area, vertical, sb, cb - half_c),
                sc_point(area, vertical, sb, cb + half_c),
                sc_point(area, vertical, sa, ca + half_c),
            ];
            paint_poly(window, &pts, col);
        }
    }
    if cap_px > 0.3 {
        for ex in [bx0, bx1] {
            let cc = c_at(ex).clamp(half_c, 1.0 - half_c);
            let (px0, py0) = sc_point(area, vertical, if span > 0.0 { ex / span } else { 0.0 }, cc);
            paint_circle_px(window, px0, py0, cap_px, col);
        }
    }
}

/// Periodic waveform shapes selectable per style (0 Sine, 1 Pulse, 2 Triangle,
/// 3 Saw, 4 Square, 5 Bounce). Input phase in radians, output ≈ -1..1.
fn curve_wave(kind: i32, p: f32) -> f32 {
    match kind {
        1 => {
            let c = p.cos();
            ((2.0 * ((c - 1.0) * 2.8).exp() - 0.5) / 1.15).clamp(-0.6, 1.35)
        }
        2 => (2.0 / std::f32::consts::PI) * p.sin().clamp(-1.0, 1.0).asin(),
        3 => ((p / std::f32::consts::TAU).rem_euclid(1.0) * 2.0 - 1.0) * 0.85,
        4 => {
            if p.sin() >= 0.0 {
                0.82
            } else {
                -0.82
            }
        }
        5 => -(p.cos().abs() * 2.0 - 1.0),
        _ => p.sin(),
    }
}

fn mix_hsla(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let t = t.clamp(0.0, 1.0);
    // Hue lives in 0..1: always travel the short arc so a pink -> blue neon
    // tube goes through magenta/violet instead of sweeping through green.
    let mut dh = b.h - a.h;
    dh -= (dh + 0.5).floor();
    Hsla {
        h: (a.h + dh * t).rem_euclid(1.0),
        s: a.s + (b.s - a.s) * t,
        l: a.l + (b.l - a.l) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

/// Native painter for every selectable bar style. `ratio` is the real value
/// (progress or volume). The progress bar and the volume bar each pass their
/// own configuration, so they can use different styles/parameters/colours.
/// Bars are intentionally NOT music-reactive: the rhythm lives only in the
/// independent strip. No track background is drawn unless its opacity is raised.
#[allow(clippy::too_many_arguments)]
fn paint_bar(
    window: &mut Window,
    area: Bounds<Pixels>,
    id: &'static str,
    kind: BarKind,
    vertical: bool,
    ratio: f32,
    f: &FloatingSettings,
    fg: Hsla,
    time: f32,
    _energy: f32,
    _playing: bool,
) {
    let raw_area = area;
    // 除内嵌的极简圆角 / 极简方条外，其余条样式由插件包提供；未安装时回退为极简圆角。
    let style = {
        let s = bar_style_of(f, kind);
        if crate::style_pack::bar_style_available(s) {
            s
        } else {
            FloatingBarStyle::Solid
        }
    };
    // Padding splits by axis: the cross-axis (thickness) reserve keeps halos,
    // glow, ripples and thumbs from being clipped, while the length-axis
    // reserve only applies to the wavy sliders (which own an end margin).
    // Every other bar fills the full available length so its ends sit flush
    // against the container instead of showing a recessed gap.
    let pad_cross = bar_pad_for(f, kind);
    let pad_along = if matches!(style, FloatingBarStyle::Wave | FloatingBarStyle::WaveM2) {
        pad_cross
    } else {
        0.0
    };
    let ox = f32::from(raw_area.origin.x);
    let oy = f32::from(raw_area.origin.y);
    let ow = f32::from(raw_area.size.width);
    let oh = f32::from(raw_area.size.height);
    let (rx, ry, rw, rh) = if vertical {
        (ox + pad_cross, oy + pad_along, ow - 2.0 * pad_cross, oh - 2.0 * pad_along)
    } else {
        (ox + pad_along, oy + pad_cross, ow - 2.0 * pad_along, oh - 2.0 * pad_cross)
    };
    if rw < 1.0 || rh < 1.0 {
        return;
    }
    // Painted inside the inset area; the surrounding padding is reserved room
    // for halos, glow, ripples and thumbs so nothing is ever clipped.
    let area = Bounds::new(point(px(rx), px(ry)), size(px(rw), px(rh)));
    let params = bar_params_of(f, kind);
    let colors_map = bar_colors_of(f, kind);
    let color_source = if kind == BarKind::Volume { &f.vol_color_source } else { &f.bar_color_source };
    let use_dedicated_colors = color_source
        .get(fp::style_key(style))
        .copied()
        .unwrap_or(0)
        == 1;
    let mode = bar_mode_of(f, kind);
    let custom = bar_custom_of(f, kind);
    let script = bar_script_of(f, kind);
    let speed = bar_speed_of(f, kind);
    let intensity = bar_intensity_of(f, kind);
    let (track_hex, track_alpha) = bar_track_of(f, kind);
    let track_col = color(&track_hex, track_alpha, [255, 255, 255, 255]);
    // Decorative time-based motion belongs to each style's own Speed and is
    // independent from the rhythm strip / old beat sync flag. (The legacy
    // `bar_rhythm` switch was invisible in the UI; honouring it froze Colour
    // Flow, Jelly and Wavy Slider animation for existing configs.)
    let anim = speed > 0.001;
    let time = if anim { time } else { 0.0 };
    let pulse = 0.0_f32;
    let unplayed = color(&f.unplayed_color, f.unplayed_opacity, [200, 208, 220, 255]);
    let span = if vertical {
        f32::from(area.size.height)
    } else {
        f32::from(area.size.width)
    };
    let cross = if vertical {
        f32::from(area.size.width)
    } else {
        f32::from(area.size.height)
    };
    let ratio = ratio.clamp(0.0, 1.0);
    let pv = |k: &str| -> f32 { fp::pval(params, k) };
    let col_at = |phase: f32| -> Hsla {
        styled_color_full(
            f,
            fg,
            unplayed,
            mode,
            phase.clamp(0.0, 1.0),
            time,
            pulse,
            true,
            custom,
            script,
            0.0,
            speed,
        )
    };
    let ov = |k: &str| -> Option<Hsla> {
        if !use_dedicated_colors {
            return None;
        }
        // Dedicated source is self-contained: a slot the user has not edited
        // falls back to the style's own macaron default, never to the general
        // colour mode (the two sources can never mix).
        let hex = colors_map
            .get(k)
            .map(|s| s.as_str())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| fp::default_style_color(k));
        if hex.is_empty() {
            return None;
        }
        parse_hex_rgba(hex).map(|[r, g, b, _]| rgb_hsla(r, g, b, 1.0))
    };
    let oc = |k: &str, fallback: Hsla| -> Hsla {
        match ov(k) {
            Some(c) => Hsla { a: fallback.a, ..c },
            None => fallback,
        }
    };
    let white = |a: f32| Hsla { h: 0.0, s: 0.0, l: 1.0, a };
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;

    // Opt-in track background (never drawn by default).
    if track_alpha > 0.002 && !matches!(style, FloatingBarStyle::Wave | FloatingBarStyle::WaveM2) {
        match style {
            FloatingBarStyle::Solid => {
                // Length + thickness both span the whole bar area so the pill
                // matches Square's footprint; the legacy `solid.inset` value
                // is intentionally ignored (it used to recess both ends).
                paint_round_slice(
                    window,
                    area,
                    vertical,
                    0.0,
                    1.0,
                    0.0,
                    1.0,
                    pv("solid.radius"),
                    track_col,
                );
            }
            FloatingBarStyle::Square => {
                paint_round_slice(window, area, vertical, 0.0, 1.0, 0.0, 1.0, pv("square.radius"), track_col);
            }
            _ => {
                window.paint_quad(fill(axis_rect(area, vertical, 0.0, 1.0, 0.0, 1.0), track_col));
            }
        }
    }

    match style {
        FloatingBarStyle::Solid => {
            // Minimal rounded pill. Nothing else: no gloss required, no beat.
            // Full area along both axes (no legacy inset) and full thickness
            // (0..1) so the capsule is exactly as tall/long as Square/other
            // styles and its round caps sit flush on the container edges.
            let (s0, s1) = (0.0_f32, 1.0_f32);
            let r = pv("solid.radius").clamp(0.0, 1.0);
            let gloss = pv("solid.gloss").clamp(0.0, 1.0);
            if ratio <= 0.004 {
                let nub = 0.028_f32.min(s1 - s0);
                paint_round_slice(window, area, vertical, s0, s0 + nub, 0.0, 1.0, r, shade(col_at(0.0), 0.0, 0.55));
            } else {
                let sf = s0 + (s1 - s0) * ratio;
                let rainbow_like = matches!(
                    mode,
                    FloatingBarColorMode::Gradient | FloatingBarColorMode::Rainbow | FloatingBarColorMode::Script
                );
                if rainbow_like {
                    // Colour Gradient / Colour Flow / Gradient Script sample the
                    // palette along the FILLED length (0..1 across what is
                    // currently filled), so even a short bar shows the whole
                    // colour range. The outer silhouette is the full pill, never
                    // a stack of independently rounded chunks.
                    paint_round_gradient_slice(
                        window,
                        area,
                        vertical,
                        s0,
                        sf,
                        r,
                        |t| col_at(t.clamp(0.0, 1.0)),
                    );
                } else {
                    paint_round_slice(window, area, vertical, s0, sf, 0.0, 1.0, r, col_at(0.5));
                }
                if gloss > 0.01 && sf - s0 > 0.035 {
                    let len = sf - s0;
                    paint_round_slice(
                        window,
                        area,
                        vertical,
                        s0 + len * 0.05,
                        sf - len * 0.05,
                        0.16,
                        0.34,
                        0.9,
                        white(0.22 * gloss),
                    );
                }
            }
        }
        FloatingBarStyle::Square => {
            // Minimal square-ended bar; default is a true right-angle block.
            // `r` is a 0..1 fraction of the smaller half-dimension (1 = pill).
            let r = pv("square.radius").clamp(0.0, 1.0);
            let gloss = pv("square.gloss").clamp(0.0, 1.0);
            let gap_px = pv("square.gap").clamp(0.0, 8.0);
            if ratio <= 0.004 {
                let nub = 0.028_f32.min(1.0);
                paint_round_slice(window, area, vertical, 0.0, nub, 0.0, 1.0, r, shade(col_at(0.0), 0.0, 0.55));
            } else if gap_px < 0.5 {
                if matches!(
                    mode,
                    FloatingBarColorMode::Gradient | FloatingBarColorMode::Rainbow | FloatingBarColorMode::Script
                ) {
                    paint_round_gradient_slice(
                        window,
                        area,
                        vertical,
                        0.0,
                        ratio,
                        r,
                        |t| col_at(t.clamp(0.0, 1.0)),
                    );
                } else {
                    paint_round_slice(window, area, vertical, 0.0, ratio, 0.0, 1.0, r, col_at(0.5));
                }
                if gloss > 0.01 && ratio * span > 4.0 {
                    paint_round_slice(window, area, vertical, 0.01, ratio - 0.01, 0.14, 0.32, 0.4, white(0.16 * gloss));
                }
            } else {
                // Optional block gap: square tiles along the filled length.
                let cell = (cross * 0.6).max(5.0);
                let step = cell + gap_px;
                let filled_px = span * ratio;
                let mut a = 0.0_f32;
                let mut guard = 0;
                while a < filled_px && guard < 200 {
                    let a1 = (a + cell).min(filled_px);
                    let (x0, y0, x1, y1) = if vertical {
                        (
                            f32::from(area.origin.x),
                            f32::from(area.origin.y) + span - a1,
                            f32::from(area.origin.x) + cross,
                            f32::from(area.origin.y) + span - a,
                        )
                    } else {
                        (
                            f32::from(area.origin.x) + a,
                            f32::from(area.origin.y),
                            f32::from(area.origin.x) + a1,
                            f32::from(area.origin.y) + cross,
                        )
                    };
                    let rr = r * ((x1 - x0).min(y1 - y0)) * 0.5;
                    paint_round_box_px(
                        window,
                        x0,
                        y0,
                        x1,
                        y1,
                        rr,
                        col_at(((a + a1) * 0.5 / span).clamp(0.0, 1.0)),
                    );
                    if gloss > 0.01 {
                        let gy0 = y0 + (y1 - y0) * 0.16;
                        let gy1 = y0 + (y1 - y0) * 0.34;
                        window.paint_quad(fill(
                            Bounds::new(point(px(x0 + 1.0), px(gy0)), size(px((x1 - x0 - 2.0).max(0.0)), px((gy1 - gy0).max(0.0)))),
                            white(0.16 * gloss),
                        ));
                    }
                    a += step;
                    guard += 1;
                }
            }
        }
        FloatingBarStyle::Jelly => {
            let mut c = jelly_palette(f, fg, unplayed, mode, custom, script, time, speed, pulse);
            if let Some(x) = ov("jelly.top") {
                c.top = hsl_to_rgb(x.h, x.s, x.l);
            }
            if let Some(x) = ov("jelly.bottom") {
                c.bottom = hsl_to_rgb(x.h, x.s, x.l);
            }
            if let Some(x) = ov("jelly.glow") {
                c.glow = hsl_to_rgb(x.h, x.s, x.l);
            }
            let mut tn = JellyTuning::default();
            tn.smoke_scale = pv("jelly.texture").clamp(0.02, 1.5);
            tn.octaves = pv("jelly.octaves").round().clamp(1.0, 4.0) as u32;
            tn.quality = pv("jelly.quality").clamp(0.08, 2.0);
            tn.smoke_speed = pv("jelly.smokeSpeed");
            tn.smoke_stir = pv("jelly.stir");
            tn.smoke_density = pv("jelly.density") * (0.88 + 0.12 * intensity.min(1.6));
            tn.light_falloff = pv("jelly.light");
            tn.jelly_bounce = pv("jelly.bounce");
            tn.level_damp = pv("jelly.damp");
            tn.squeeze_amt = pv("jelly.squeeze");
            tn.corner_radius = pv("jelly.corner");
            tn.edge_glow_thick = pv("jelly.glowThick");
            tn.edge_glow_bright = pv("jelly.glowBright") * (0.55 + 0.45 * intensity.min(2.0));
            tn.edge_glow_left = pv("jelly.glowLeft");
            tn.edge_glow_right = pv("jelly.glowRight");
            tn.edge_glow_spill = pv("jelly.glowSpill");
            tn.base_bright = pv("jelly.bright") * (0.85 + 0.15 * intensity.min(1.8));
            tn.feather = pv("jelly.feather").clamp(0.0, 1.0);
            tn.bubbles = pv("jelly.bubbles");
            tn.bubble_size = pv("jelly.bubbleSize").max(0.05);
            tn.hue_cycle = if use_dedicated_colors { 0.0 } else { pv("jelly.hueCycle").max(0.0) };
            let (aw, ah) = if vertical { (cross, span) } else { (span, cross) };
            // Generic Speed scales the liquid flow, bubbles and rolling top as
            // well as the palette drift (all default to 1.0 = unchanged).
            let liquid_t = if anim { time * speed.max(0.0) } else { 0.0 };
            if let Some(image) =
                floating_art::jelly_frame(id, vertical, aw, ah, ratio, liquid_t, anim, anim, 1.0, c, tn)
            {
                let _ = window.paint_image(area, area, Corners::default(), image, 0, false);
            }
        }
        FloatingBarStyle::Wave => {
            // Material 3 wavy slider — port of mahozad/wavy-slider
            // `material3/WavySlider.kt`: a thick rounded inactive track, a thin
            // marching-wave active centerline (stroked round, like the
            // reference `Stroke(Round join, Round cap)`), a vertical pill
            // handle separated by the thumb-track gap, and an optional stop
            // dot. Curve shape, bend multipliers and torsion are extra knobs.
            let fit = (bar_thickness_for(f, kind) / 16.0).max(0.05);
            let curve = pv("wave.curve").round() as i32;
            let lambda = pv("wave.length").max(0.5);
            let wave_h = pv("wave.height").max(0.0) * fit;
            let velocity = pv("wave.velocity").max(0.0);
            let wave_t = pv("wave.thickness").max(0.3) * fit;
            let incremental = pv("wave.incremental").round() >= 1.0;
            let gap = pv("wave.gap").max(0.0) * fit;
            let thumb_w = (pv("wave.thumbW").max(0.5) * fit).min(span * 0.40).max(0.5);
            let thumb_h = pv("wave.thumbH").max(1.0) * fit;
            let thumb_shape = pv("wave.thumbShape").round() as i32;
            let amp_top = pv("wave.ampTop");
            let amp_bot = pv("wave.ampBottom");
            let twist = pv("wave.twist");
            let anim_px = if anim { time * velocity * speed.max(1.0) } else { 0.0 };

            // Thumb center maps onto the fraction across the remaining track,
            // exactly like the reference layout (track offset by half the
            // handle width).
            let margin = thumb_w * 0.5;
            let pos_px = margin + (span - 2.0 * margin).max(1.0) * ratio;
            let end_gap = if gap > 0.0 { thumb_w * 0.5 + gap } else { 0.0 };

            // 仅绘制"已播放"部分：已播放波浪曲线 + 滑块。未播放轨道与终点圆点不再绘制。

            // Active wavy centerline from the start edge to the thumb gap.
            let line_ov = ov("wave.line");
            if ratio > 0.0005 {
                let x_start = wave_t * 0.5;
                let x_end = pos_px - end_gap - wave_t * 0.5;
                if x_end > x_start + 0.5 {
                    let center_off = |a: f32| -> f32 {
                        let p = (a + anim_px) / lambda * std::f32::consts::TAU;
                        let s = curve_wave(curve, p);
                        let am = if s >= 0.0 { amp_top } else { amp_bot };
                        let ramp = if incremental {
                            ((a - x_start) / (x_end - x_start).max(1.0)).clamp(0.0, 1.0)
                        } else {
                            1.0
                        };
                        let u = (a / span).clamp(0.0, 1.0);
                        s * am * wave_h * ramp + twist * (u - 0.5) * cross * 0.16
                    };
                    let steps = (((x_end - x_start) / 1.6).ceil() as usize).clamp(2, 220);
                    let mut pts: Vec<(f32, f32)> = Vec::with_capacity(steps + 1);
                    for i in 0..=steps {
                        let a = x_start + (x_end - x_start) * i as f32 / steps as f32;
                        pts.push(sc_point(area, vertical, a / span, 0.5 + center_off(a) / cross));
                    }
                    let col = match line_ov {
                        Some(c) => Hsla { a: 0.97, ..c },
                        None => Hsla { a: 0.97, ..col_at(0.5) },
                    };
                    paint_stroke_polyline(window, &pts, wave_t, col);
                }
            }

            // Thumb / handle, sitting at the track centre line.
            let (tx, ty) = sc_point(area, vertical, (pos_px / span).clamp(0.0, 1.0), 0.5);
            let tc = oc("wave.thumb", col_at(ratio.clamp(0.0, 1.0)));
            paint_thumb_shape(window, tx, ty, vertical, thumb_w, thumb_h, thumb_shape, tc);
        }
        FloatingBarStyle::WaveM2 => {
            // Material 2 wavy slider — faithful port of mahozad/wavy-slider
            // `material/WavySlider.kt`: thin active squiggle and straight
            // inactive line (both 4dp), a 20dp circular thumb (radius 10dp)
            // inset by its own radius, elevation shadow and touch ripple.
            let fit = (bar_thickness_for(f, kind) / 16.0).max(0.05);
            let curve = pv("wavem2.curve").round() as i32;
            let lambda = pv("wavem2.length").max(0.5);
            let wave_h = pv("wavem2.height").max(0.0) * fit;
            let velocity = pv("wavem2.velocity").max(0.0);
            let wave_t = pv("wavem2.thickness").max(0.3) * fit;
            let track_t = pv("wavem2.trackThickness").max(0.0) * fit;
            let incremental = pv("wavem2.incremental").round() >= 1.0;
            let thumb_r = (pv("wavem2.thumbRadius").max(0.5) * fit).min(span * 0.42).max(0.5);
            let shape_sel = pv("wavem2.thumbShape").round() as i32;
            let thumb_shape = [1, 2, 3, 4, 0][shape_sel.clamp(0, 4) as usize];
            let elev = pv("wavem2.elevation").max(0.0) * fit;
            let ripple = pv("wavem2.ripple").max(0.0) * fit;
            let amp_top = pv("wavem2.ampTop");
            let amp_bot = pv("wavem2.ampBottom");
            let twist = pv("wavem2.twist");
            let anim_px = if anim { time * velocity * speed.max(1.0) } else { 0.0 };
            let margin = thumb_r;
            let usable = (span - 2.0 * margin).max(1.0);
            let pos_px = margin + usable * ratio;
            let end_x = margin + usable;
            // Reference treats `waveHeight` as the peak deviation from the
            // centre line (half the crest-to-trough excursion), so the wave
            // height is used directly instead of being halved again.
            let amp_px = wave_h;

            // Inactive straight line from the thumb to the end.
            if track_t > 0.1 && end_x > pos_px + 0.8 {
                let tcol = oc(
                    "wavem2.track",
                    if track_alpha > 0.002 {
                        Hsla { a: track_alpha.min(1.0), ..track_col }
                    } else {
                        Hsla { a: 0.34, ..col_at(0.985) }
                    },
                );
                let (x0, y0) = sc_point(area, vertical, pos_px / span, 0.5);
                let (x1, y1) = sc_point(area, vertical, end_x / span, 0.5);
                paint_line_px(window, x0, y0, x1, y1, track_t, tcol);
            }

            // Active squiggle.
            let line_ov = ov("wavem2.line");
            if ratio > 0.0005 && pos_px > margin + 0.8 {
                let off_at = |along_px: f32| -> f32 {
                    let p = (along_px + anim_px) / lambda * std::f32::consts::TAU;
                    let s = curve_wave(curve, p);
                    let am = if s >= 0.0 { amp_top } else { amp_bot };
                    let ramp = if incremental {
                        ((along_px - margin) / (pos_px - margin).max(1.0)).clamp(0.0, 1.0)
                    } else {
                        1.0
                    };
                    let u = ((along_px - margin) / usable).clamp(0.0, 1.0);
                    s * am * amp_px * ramp + twist * (u - 0.5) * cross * 0.16
                };
                let steps = (((pos_px - margin) / 1.4).ceil() as usize).clamp(2, 420);
                let mut prev = sc_point(area, vertical, margin / span, 0.5 + off_at(margin) / cross);
                for i in 1..=steps {
                    let along = margin + (pos_px - margin) * i as f32 / steps as f32;
                    let cur = sc_point(area, vertical, along / span, 0.5 + off_at(along) / cross);
                    let col = match line_ov {
                        Some(c) => Hsla { a: 0.98, ..c },
                        None => Hsla { a: 0.98, ..col_at((along / pos_px.max(1.0)).clamp(0.0, 1.0)) },
                    };
                    paint_line_px(window, prev.0, prev.1, cur.0, cur.1, wave_t, col);
                    prev = cur;
                }
            }

            // Thumb: optional touch ripple, elevation shadow, then shape.
            let (tx, ty) = sc_point(area, vertical, (pos_px / span).clamp(0.0, 1.0), 0.5);
            let tc = oc("wavem2.thumb", col_at(ratio.clamp(0.0, 1.0)));
            if ripple > thumb_r && anim {
                let rcol = oc("wavem2.ripple", Hsla { a: 0.13, ..tc });
                paint_circle_px(window, tx, ty, ripple, Hsla { a: 0.11, ..rcol });
            }
            let (t_along, t_across) = if thumb_shape == 0 { (thumb_r * 1.5, thumb_r * 2.0) } else { (thumb_r * 2.0, thumb_r * 2.0) };
            if elev > 0.05 {
                paint_thumb_shape(window, tx, ty + 1.6 * elev, vertical, t_along * 1.04, t_across * 1.04, thumb_shape, Hsla { h: 0.0, s: 0.0, l: 0.02, a: 0.22 });
            }
            paint_thumb_shape(window, tx, ty, vertical, t_along, t_across, thumb_shape, tc);
        }
        FloatingBarStyle::Mosaic => {
            // True pixel-mosaic tiles: cheap axis-aligned rounded quads in a
            // grid, stepping in whole cells so the pattern feels pixelated.
            let ox = f32::from(area.origin.x);
            let oy = f32::from(area.origin.y);
            let w = f32::from(area.size.width);
            let h = f32::from(area.size.height);
            let block = pv("mosaic.block").clamp(1.0, 400.0);
            let gap = pv("mosaic.gap").clamp(0.0, 400.0);
            let rows = pv("mosaic.rows").round().clamp(1.0, 24.0) as usize;
            let round = pv("mosaic.round").clamp(0.0, 1.0);
            let checker = pv("mosaic.checker") >= 0.5;
            let m_speed = pv("mosaic.speed").max(0.0) * speed.max(1.0);
            let fade = pv("mosaic.fade").clamp(0.0, 1.0);
            let filled_px = span * ratio;
            if filled_px < 0.8 {
                return;
            }
            let cols = ((filled_px / block).ceil() as usize).clamp(1, 900);
            let row_h = cross / rows as f32;
            let shift = if anim { (time * m_speed * 1.5).floor() as i32 } else { 0 };
            let alt_ov = ov("mosaic.alt");
            let inset = (gap * 0.5).min(block * 0.3);
            let cross_gap = (gap * 0.5).min(row_h * 0.3);
            for i in 0..cols {
                // First tile starts at 0, the tile touching the fill head ends
                // exactly on it; interior seams keep the half-gap on both sides.
                let last_col = i + 1 == cols;
                let a0 = if i == 0 { 0.0 } else { i as f32 * block + inset };
                let a1 = if last_col { filled_px } else { ((i + 1) as f32 * block - inset).min(filled_px) };
                if a1 <= a0 + 0.3 {
                    continue;
                }
                for j in 0..rows {
                    if checker && ((i as i32 + shift + j as i32) & 1) == 0 {
                        continue;
                    }
                    // Outer rows touch the bar's top/bottom edges; inner rows
                    // keep the cross-axis gap.
                    let c0 = if j == 0 { 0.0 } else { j as f32 * row_h + cross_gap };
                    let c1 = if j + 1 == rows { cross } else { ((j + 1) as f32 * row_h - cross_gap).max(c0 + 0.4) };
                    let (x0, y0, x1, y1) = if vertical {
                        (ox + c0, oy + h - a1, ox + c1, oy + h - a0)
                    } else {
                        (ox + a0, oy + c0, ox + a1, oy + c1)
                    };
                    let mid = (a0 + a1) * 0.5;
                    let ph = ((mid / filled_px).clamp(0.0, 1.0) * 0.96).clamp(0.0, 1.0);
                    let base = match alt_ov {
                        Some(c) if ((i + j) & 1) == 1 => c,
                        _ => col_at(ph),
                    };
                    let depth = if rows > 1 {
                        let row_u = j as f32 / (rows - 1) as f32;
                        (1.0 - row_u * 0.5) * fade
                    } else {
                        0.0
                    };
                    let col = shade(base, 0.06 - 0.12 * depth, 0.98);
                    let r = round * 0.5 * ((x1 - x0).min(y1 - y0)).max(0.0);
                    paint_round_box_px(window, x0, y0, x1, y1, r, col);
                }
            }
        }
        FloatingBarStyle::Segments => {
            let count = pv("seg.count").round().max(1.0).min(400.0) as usize;
            let gap = pv("seg.gap").clamp(0.0, 2.0);
            let r = pv("seg.round").clamp(0.0, 1.0);
            let sheen = pv("seg.sheen").max(0.0);
            let sheen_speed = pv("seg.speed").max(0.0) * speed.max(1.0);
            let seg_len = 1.0 / count as f32;
            let gap_s = seg_len * gap * 0.5;
            let filled = ratio * count as f32;
            let wave_pos = (time * 0.55 * sheen_speed).rem_euclid(1.6) - 0.3;
            for i in 0..count {
                let start = i as f32 / count as f32;
                let end = start + seg_len;
                if start >= ratio - 0.0005 {
                    continue;
                }
                let vis = (ratio - start) / seg_len;
                // Only inner seams get a half gap: the very first segment starts
                // at 0 and the segment that reaches the fill head / end sits
                // flush on it, so the row spans the full bar length.
                let s0 = if i == 0 { 0.0 } else { start + gap_s };
                let s1 = if vis >= 1.0 {
                    if i + 1 == count { 1.0 } else { end - gap_s }
                } else {
                    (start + seg_len * vis).max(s0 + 0.004)
                };
                let mid = (i as f32 + 0.5) / count as f32;
                let col_phase = (mid / ratio.max(1e-3)).clamp(0.0, 1.0);
                let col = col_at(col_phase);
                // Full thickness (0..1), same as Solid/Square.
                paint_round_slice(window, area, vertical, s0, s1, 0.0, 1.0, r, Hsla { a: 0.95, ..col });
                if sheen > 0.01 && vis > 0.2 && i < filled as usize {
                    let d = (mid - wave_pos).abs();
                    let k = (1.0 - d / 0.22).clamp(0.0, 1.0);
                    if k > 0.01 {
                        paint_round_slice(window, area, vertical, s0, s1, 0.2, 0.8, r, white(0.34 * sheen * k));
                    }
                }
            }
        }
        FloatingBarStyle::Glow => {
            // Real neon tube: stacked soft halos, saturated tube body with a
            // gradient between two neon colours, hot inner line and white core.
            if ratio <= 0.004 {
                return;
            }
            let tube_frac = pv("neon.tube").clamp(0.02, 1.0);
            let inten = (0.45 + 0.55 * intensity.max(0.0)).clamp(0.15, 3.0);
            let halo = pv("neon.halo").max(0.0) * (0.6 + 0.4 * intensity.max(0.0));
            let glow = pv("neon.glow").max(0.0) * inten;
            let core_frac = pv("neon.core").clamp(0.0, 0.95);
            let n_speed = pv("neon.speed").max(0.0) * speed.max(1.0);
            let pulse_amt = pv("neon.pulse").max(0.0) * inten;
            let roundness = pv("neon.round").clamp(0.0, 1.0);
            let breath = if anim {
                (1.0 + pulse_amt * 0.22 * (time * n_speed * 2.4).sin()).max(0.05)
            } else {
                1.0
            };
            let tube_c = tube_frac.clamp(0.02, 1.0); // fraction of cross
            // Saturated neon ink: pastel colour modes are pushed into vivid,
            // luminous tube colours so a neon tube never turns into a pale
            // white line.
            let neonize = |c: Hsla| -> Hsla {
                if c.s < 0.18 {
                    Hsla { h: 0.95, s: 0.92, l: 0.58, a: c.a }
                } else {
                    Hsla {
                        h: c.h,
                        s: (c.s * 1.15).max(0.86).min(1.0),
                        l: c.l.clamp(0.46, 0.60),
                        a: c.a,
                    }
                }
            };
            // Gradient endpoints: explicit overrides keep the exact colour,
            // otherwise the colour mode is neonized along the fill.
            let ca = ov("neon.a").unwrap_or_else(|| neonize(col_at(0.08)));
            let cb = ov("neon.b").unwrap_or_else(|| neonize(col_at(0.92)));
            let avg = neonize(mix_hsla(ca, cb, 0.5));
            // Outer halos (widest first): three stacked translucent layers.
            let hw = (tube_c * 0.5 * halo).clamp(tube_c * 0.5, 0.95);
            paint_round_slice(window, area, vertical, 0.0, ratio, 0.5 - hw, 0.5 + hw, 1.0, Hsla { a: (0.10 * glow * breath).clamp(0.0, 0.60), ..avg });
            let hw2 = (hw * 0.78).max(tube_c * 0.55).min(0.86);
            paint_round_slice(window, area, vertical, 0.0, ratio, 0.5 - hw2, 0.5 + hw2, 1.0, Hsla { a: (0.20 * glow * breath).clamp(0.0, 0.70), ..avg });
            let hw3 = (hw2 * 0.80).max(tube_c * 0.55).min(0.74);
            paint_round_slice(window, area, vertical, 0.0, ratio, 0.5 - hw3, 0.5 + hw3, 1.0, Hsla { a: (0.36 * glow * breath).clamp(0.0, 0.80), ..avg });
            // Tube body: chunked gradient rects + round end caps.
            let body_half = tube_c * 0.5;
            let (c0, c1) = ((0.5 - body_half).clamp(0.0, 0.5), (0.5 + body_half).clamp(0.5, 1.0));
            // Round caps sit *inside* the filled span with radius cap_px so the
            // outer edge of each cap lands exactly on 0 and ratio (previously
            // the caps were centred on 0 / ratio and half of them was clipped,
            // which made the tube look cut off at both ends).
            let cap_px = if roundness > 0.5 {
                (body_half * cross).min(span * ratio * 0.5)
            } else {
                0.0
            };
            let cap_frac = if span > 0.0 { cap_px / span } else { 0.0 };
            let (t0, t1) = (cap_frac.min(ratio * 0.5), (ratio - cap_frac).max(ratio * 0.5));
            let body_len = ((t1 - t0) * span).max(0.0);
            if body_len > 0.05 {
                let chunks = (body_len / 14.0).ceil().clamp(2.0, 40.0) as usize;
                for i in 0..chunks {
                    let a0 = t0 + (t1 - t0) * i as f32 / chunks as f32;
                    let a1 = t0 + (t1 - t0) * (i + 1) as f32 / chunks as f32;
                    let mid = (i as f32 + 0.5) / chunks as f32;
                    let c = mix_hsla(ca, cb, mid);
                    let bright = Hsla { h: c.h, s: c.s, l: (c.l + 0.06).clamp(0.48, 0.68), a: 0.98 };
                    paint_round_slice(window, area, vertical, a0, (a1 + 0.0015).min(t1), c0, c1, 0.0, bright);
                }
            }
            if roundness > 0.5 && cap_px > 0.3 {
                for (a, c) in [(t0, ca), (t1, cb)] {
                    let (x, y) = sc_point(area, vertical, a, 0.5);
                    paint_circle_px(window, x, y, cap_px, Hsla { a: 0.98, ..c });
                }
            }
            // Inner hot line (lighter tint of the tube colour) + white-hot core.
            let inner_half = body_half * 0.56;
            paint_round_slice(window, area, vertical, 0.0, ratio, (0.5 - inner_half).min(0.5), (0.5 + inner_half).max(0.5), 1.0, Hsla { a: 0.42 + 0.25 * glow, h: avg.h, s: avg.s * 0.80, l: (avg.l + 0.24).min(0.86) });
            let core_half = body_half * core_frac.min(0.62);
            let core_col = oc("neon.core", white(0.96));
            paint_round_slice(window, area, vertical, 0.0, ratio, (0.5 - core_half).min(0.5), (0.5 + core_half).max(0.5), 1.0, Hsla { a: 0.96, ..core_col });
            // Glowing tip orb at the head. Clamp its centre so each halo ring stays
            // inside the bar area at both ends instead of being clipped by the
            // window edge when ratio is near 0 or 1.
            let head_px = ratio * span;
            let tip_at = |r: f32| -> (f32, f32) {
                let rr = r.min(span * 0.5).max(0.0);
                let along = head_px.clamp(rr, (span - rr).max(rr));
                sc_point(area, vertical, if span > 0.0 { along / span } else { 0.0 }, 0.5)
            };
            let (hx, hy) = tip_at(body_half * cross * 1.55);
            paint_circle_px(window, hx, hy, body_half * cross * 1.55, Hsla { a: 0.28 * glow * breath, ..cb });
            let (mx, my) = tip_at(body_half * cross * 0.72);
            paint_circle_px(window, mx, my, body_half * cross * 0.72, Hsla { a: 0.95, ..cb });
            let (cx0, cy0) = tip_at(body_half * cross * 0.32);
            paint_circle_px(window, cx0, cy0, body_half * cross * 0.32, white(0.92));
        }
        FloatingBarStyle::Bubbles => {
            // Rising, wobbling bubbles inside the filled range. No background
            // plate at all: the value is shown purely by the bubble column.
            if ratio <= 0.004 {
                return;
            }
            let count = (pv("bubble.count").round().clamp(1.0, 300.0)
                * (0.55 + 0.45 * intensity.max(0.0)).clamp(0.25, 2.0))
            .round()
            .clamp(1.0, 300.0) as usize;
            let size = pv("bubble.size").max(0.05) * (0.75 + 0.25 * intensity.max(0.0)).clamp(0.4, 2.0);
            let b_speed = pv("bubble.speed").max(0.0) * speed.max(1.0);
            let wobble = pv("bubble.wobble").max(0.0) * (0.65 + 0.35 * intensity.max(0.0)).clamp(0.3, 2.0);
            let alpha = pv("bubble.opacity").clamp(0.0, 1.0);
            let glow = pv("bubble.glow").max(0.0) * (0.45 + 0.55 * intensity.max(0.0)).clamp(0.15, 3.0);
            let tint = ov("bubble.tint");
            // Cap the radius so a bubble + its glow always stays inside the
            // reserved padding and can never be clipped by the window edge.
            let base_r = (cross * 0.30).clamp(1.5, 9.0).max(1.5) * size;
            let r_max = (cross * 0.42).max(1.5);
            let filled_px = span * ratio;
            for i in 0..count {
                // Slots run 0..count-1 and wrap seamlessly. The slot at 0 has
                // its centre at r (circle touches the bar start), the slot at
                // count-1 has its centre at filled_px - r (touches the fill
                // head), so the bubble column spans the full value length
                // without ever being clipped at either end.
                let seed = i as f32 * 1.618_034;
                let drift = if anim {
                    time * b_speed * 0.22 * (0.75 + 0.5 * (seed * 2.3).sin().abs()) * count as f32
                } else {
                    0.0
                };
                let slot = (i as f32 + drift).rem_euclid(count as f32);
                let u = (slot / (count as f32 - 1.0).max(1.0)).min(1.0);
                let wob = (time * (1.3 + 0.7 * b_speed) + seed * 3.1).sin() * wobble.min(8.0) * 0.24;
                let r = (base_r * (0.55 + 0.55 * ((seed * 1.7).sin().abs()))).min(r_max);
                let rr = r.min(filled_px * 0.5);
                let along_px = if filled_px <= 2.0 * rr {
                    filled_px * 0.5
                } else {
                    rr + u * (filled_px - 2.0 * rr)
                };
                let along = if span > 0.0 { along_px / span } else { 0.0 };
                let travel = (0.5 - r / cross).max(0.0);
                let cc = (0.5 + wob.clamp(-1.0, 1.0) * travel).clamp(0.06, 0.94);
                let (x, y) = sc_point(area, vertical, along, cc);
                // Colour follows the travel phase (0..1), so a flow mode
                // shows its entire colour range inside the bubbles too.
                let col = tint.unwrap_or_else(|| col_at(u));
                if glow > 0.01 {
                    let gr = (r * 1.8).min(cross * 0.46);
                    let g_px = if span > 0.0 {
                        along_px.clamp(gr, (span - gr).max(gr))
                    } else {
                        0.0
                    };
                    let (gx, gy) = sc_point(area, vertical, if span > 0.0 { g_px / span } else { 0.0 }, cc);
                    paint_circle_px(window, gx, gy, gr, Hsla { a: (0.16 * glow * alpha).clamp(0.0, 0.5), ..col });
                }
                paint_circle_px(window, x, y, r, Hsla { a: alpha, ..col });
                paint_circle_px(window, x - r * 0.30, y - r * 0.30, r * 0.34, white(0.55 * alpha));
                paint_circle_px(window, x + r * 0.22, y + r * 0.24, r * 0.20, Hsla { a: 0.22 * alpha, l: 1.0, s: 0.0, h: 0.0 });
            }
        }
        FloatingBarStyle::Aurora => {
            // Self-designed "流光溢彩" (Luminous Flow): layered pastel light
            // ribbons twisting through the filled bar with a cheap translucent
            // halo and a handful of twinkling sparkles. No texture, no pixel
            // raster, only a few dozen polygons — vivid yet very light.
            if ratio <= 0.004 {
                return;
            }
            let n = pv("aurora.ribbons").round().clamp(1.0, 12.0) as usize;
            let lambda = pv("aurora.length").max(2.0);
            let bend = pv("aurora.amp").max(0.0) * cross * 0.42;
            let inten = (0.55 + 0.45 * intensity.max(0.0)).clamp(0.2, 2.2);
            let thick_frac = pv("aurora.thickness").clamp(0.03, 2.0) * inten;
            let glow = pv("aurora.glow").max(0.0) * inten;
            let a_speed = pv("aurora.speed").max(0.0) * speed.max(1.0);
            let twist = pv("aurora.twist");
            let sparkles = pv("aurora.sparkles").round().clamp(0.0, 160.0) as usize;
            let ssize = pv("aurora.sparkleSize").max(0.05);
            let end_x = span * ratio;
            let ova = ov("aurora.a");
            let ovb = ov("aurora.b");
            let ovc = ov("aurora.c");
            for layer in 0..n {
                let fk = if n <= 1 { 0.5 } else { layer as f32 / (n - 1) as f32 };
                let phase = if anim { time * a_speed * (0.65 + 0.45 * fk) } else { 0.0 };
                let lam = lambda * (1.0 + 0.38 * fk);
                let color = match layer % 3 {
                    0 => ova.unwrap_or_else(|| col_at(0.18)),
                    1 => ovb.unwrap_or_else(|| col_at(0.52)),
                    _ => ovc.unwrap_or_else(|| col_at(0.86)),
                };
                let layer_off = (fk - 0.5) * cross * 0.34;
                let c_at = |x: f32| -> f32 {
                    let p = (x + phase) / lam * std::f32::consts::TAU + layer as f32 * 1.7;
                    let w = p.sin() * 0.72 + (p * 1.73 + layer as f32 * 0.6).sin() * 0.28;
                    let off = w * bend * (0.55 + 0.45 * fk)
                        + layer_off
                        + twist * (x / span.max(1.0) - 0.5) * cross * 0.18;
                    (0.5 + off / cross).clamp(0.05, 0.95)
                };
                let half = (cross * thick_frac * (0.55 + 0.35 * fk) * 0.5).clamp(0.6, cross * 0.42);
                if glow > 0.01 {
                    let hw = (half * (1.5 + glow * 0.25)).min(cross * 0.47);
                    paint_wave_ribbon(window, area, vertical, 0.0, ratio, &c_at, hw, Hsla { a: (0.09 * glow).clamp(0.0, 0.5), ..color });
                }
                paint_wave_ribbon(window, area, vertical, 0.0, ratio, &c_at, half, Hsla { a: 0.82, ..color });
                paint_wave_ribbon(window, area, vertical, 0.0, ratio, &c_at, (half * 0.32).max(0.35), white(0.30 + 0.16 * fk));
            }
            if sparkles > 0 {
                for i in 0..sparkles {
                    let s1 = (i as f32 * 0.618_034 + 0.11).fract();
                    let s2 = (i as f32 * 0.381_966 + 0.41).fract();
                    let drift = if anim { time * 0.035 * speed.max(1.0) * (0.4 + s2) } else { 0.0 };
                    let at = ((s1 + drift).rem_euclid(1.0) * ratio).clamp(0.0, 1.0);
                    let cc = 0.16 + 0.68 * s2 + 0.08 * (time * 1.3 + i as f32).sin();
                    let tw = 0.35 + 0.65 * (time * (1.2 + s2 * 1.8) * speed.max(1.0).min(4.0) + i as f32 * 1.9).sin().abs();
                    let r = (0.8 + 1.7 * s2) * ssize;
                    // Keep sparkles + their halo inside the bar at both ends.
                    let r_clamped = r.min((span * ratio) * 0.5).min(span * 0.25);
                    let span_px = span * ratio;
                    let at_px = (at * span).clamp(r_clamped * 2.3, (span_px - r_clamped * 2.3).max(r_clamped * 2.3));
                    let at_vis = if span > 0.0 { at_px / span } else { 0.0 };
                    let (x, y) = sc_point(area, vertical, at_vis, cc.clamp(0.05, 0.95));
                    let sc = col_at(at);
                    paint_circle_px(window, x, y, r * 2.3, Hsla { a: 0.16 * tw, ..sc });
                    paint_circle_px(window, x, y, r * 0.85, Hsla { h: sc.h, s: sc.s * 0.65, l: 0.96, a: 0.55 + 0.40 * tw });
                }
            }
        }
    }
}

/// Independent decorative rhythm strip. Frequencies run low → high along the
/// strip (bottom → top vertically, left → right horizontally): every bar is a
/// real spectrum band, smoothed with fast attack / slow release and a falling
/// peak cap. The strip itself paints no background. When nothing plays, a
/// calm bass-weighted resting shape breathes in place. Never changes values.
fn rhythm_strip(
    f: &FloatingSettings,
    vertical: bool,
    // Which side of the strip hugs the toolbar: true = bars are anchored on
    // the high-c edge (right for vertical, bottom for horizontal) so the
    // side facing the toolbar forms one straight line.
    baseline_high: bool,
    bands: [f32; 24],
    live: bool,
    playing: bool,
    fg: Hsla,
    time: f32,
    energy: f32,
) -> AnyElement {
    let unplayed = color(&f.unplayed_color, f.unplayed_opacity, [200, 208, 220, 255]);
    let settings = f.clone();
    canvas(
        |_, _, _| {},
        move |area, _, window, _| {
            let w = f32::from(area.size.width);
            let h = f32::from(area.size.height);
            if w <= 2.0 || h <= 2.0 {
                return;
            }
            let style = settings.rhythm_style;
            let rp = |k: &str| -> f32 { fp::pval(&settings.rhythm_params, k) };
            // Reserve just enough feather on the cross axis to preserve the strip's
            // thickness, and a slightly wider margin at the two ENDS so halos,
            // rounded caps and peak dots on the first/last band are never cut.
            let cross_sz = if vertical { w } else { h };
            let along_sz = if vertical { h } else { w };
            let pad_cross = (cross_sz * 0.10).clamp(1.5, 4.0);
            let pad_along = (along_sz * 0.02).clamp(4.0, 12.0);
            let (pad_x, pad_y) = if vertical { (pad_cross, pad_along) } else { (pad_along, pad_cross) };
            let (rx0, ry0, rw, rh) = (
                f32::from(area.origin.x) + pad_x,
                f32::from(area.origin.y) + pad_y,
                (w - 2.0 * pad_x).max(1.0),
                (h - 2.0 * pad_y).max(1.0),
            );
            let area = Bounds::new(point(px(rx0), px(ry0)), size(px(rw), px(rh)));
            let along = if vertical { rh } else { rw };
            // Number of bands: Bars/Dots own an explicit count; Wave/Pulse
            // stay automatic from the strip length.
            let n = match style {
                FloatingRhythmStyle::Bars => rp("bars.count").round().clamp(2.0, 96.0) as usize,
                FloatingRhythmStyle::Dots => rp("dots.count").round().clamp(2.0, 96.0) as usize,
                _ => ((along / 7.5).round() as usize).clamp(12, 46),
            };
            let (vals, peaks) = floating_art::rhythm_values(
                bands,
                live && playing,
                playing,
                n,
                settings.rhythm_intensity,
                settings.rhythm_speed,
                time,
                energy,
            );
            // Adjustable amplitude curve: gamma > 1 narrows quiet bands and
            // exaggerates loud ones (small becomes smaller, big becomes bigger).
            let gamma = settings.rhythm_contrast.max(0.05);
            let curves = |v: f32| v.clamp(0.0, 1.0).powf(gamma);
            let vals: Vec<f32> = vals.into_iter().map(curves).collect();
            let peaks: Vec<f32> = peaks.into_iter().map(curves).collect();
            let n = vals.len().max(1);
            let mode = settings.rhythm_color_mode;
            let speed = settings.rhythm_speed.max(0.0);
            let pulse = if playing { energy.clamp(0.0, 1.0) } else { 0.25 };
            let col_at = |phase: f32| -> Hsla {
                styled_color_full(
                    &settings,
                    fg,
                    unplayed,
                    mode,
                    phase.clamp(0.0, 1.0),
                    time,
                    pulse,
                    true,
                    &settings.rhythm_custom_color,
                    &settings.rhythm_color_script,
                    18.0,
                    speed,
                )
            };
            let white = |a: f32| Hsla { h: 0.0, s: 0.0, l: 1.0, a };
            let slot = along / n as f32;
            let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
            let ordered = |a: f32, b: f32| if a <= b { (a.max(0.0), b.min(1.0)) } else { (b.max(0.0), a.min(1.0)) };
            // Shared growth origin for bead stems: follows the toolbar side,
            // or the opposite side when the anchor asks for it.
            let flip0 = match settings.rhythm_style {
                FloatingRhythmStyle::Bars => rp("bars.anchor").round() as i32 == 1,
                FloatingRhythmStyle::Dots => rp("dots.anchor").round() as i32 == 2,
                _ => false,
            };
            let (c_base, c_dir): (f32, f32) = if flip0 { (0.5, 1.0) } else if baseline_high { (0.98, -1.0) } else { (0.02, 1.0) };
            match style {
                FloatingRhythmStyle::Bars => {
                    // Unified spectrum: "音阶频谱" and the old mirrored "径向律动"
                    // are the same thing. `anchor` chooses the growth origin:
                    // 0 follow the toolbar side, 1 opposite side, 2 centre mirror.
                    let anchor = rp("bars.anchor").round() as i32;
                    let mirrored = anchor == 2;
                    let flip = anchor == 1;
                    let c_base = if mirrored {
                        0.5
                    } else if baseline_high ^ flip {
                        0.98
                    } else {
                        0.02
                    };
                    let c_sign = if mirrored { 1.0 } else if baseline_high ^ flip { -1.0 } else { 1.0 };
                    let max_h = rp("bars.height").clamp(0.02, 0.96);
                    let gap_px = rp("bars.gap").max(0.0);
                    // Fit the requested spacing/count into the strip: if the
                    // gaps would eat the whole strip they are shrunk instead
                    // of producing overlapping or clipped bars.
                    let gap_px = gap_px.min(slot * 0.80);
                    let thick = ((slot - gap_px).max(0.6) * rp("bars.width").max(0.02)).clamp(0.6, slot * 0.92);
                    let glow = rp("bars.glow").max(0.0);
                    let hl = rp("bars.highlight").max(0.0);
                    let peak_k = rp("bars.peak").max(0.0);
                    let round = rp("bars.round").clamp(0.0, 1.0);
                    for i in 0..n {
                        let s = (i as f32 + 0.5) / n as f32;
                        let v = vals[i].clamp(0.0, 1.0);
                        let col = col_at(s);
                        let (b0, b1) = if mirrored {
                            let half = max_h * 0.5 * v.max(0.02);
                            ((0.5 - half).clamp(0.0, 0.5), (0.5 + half).clamp(0.5, 1.0))
                        } else {
                            let tip = c_base + c_sign * max_h * v.max(0.02);
                            ordered(c_base, tip)
                        };
                        if glow > 0.01 {
                            let gp = (thick * 1.6).min(slot * 0.98);
                            paint_cbar_r(window, area, vertical, s, gp, b0, b1, round, Hsla { a: (0.16 * glow).clamp(0.0, 0.42), ..col });
                        }
                        paint_cbar_r(window, area, vertical, s, thick, b0, b1, round, Hsla { a: 0.96, ..col });
                        if hl > 0.01 {
                            let (l0, l1) = if mirrored {
                                let half = (b1 - b0) * 0.5;
                                (0.5 + half * 0.35, (0.5 + half * 0.98).min(1.0))
                            } else {
                                ordered(lerp(c_base, b1.max(b0), 0.55), if c_sign > 0.0 { b1.max(b0) } else { b0.min(b1) })
                            };
                            let (l0, l1) = ordered(l0, l1);
                            paint_cbar_r(window, area, vertical, s, (thick * 0.32).min(thick), l0, l1, round, white((hl * (0.16 + 0.14 * v)).clamp(0.0, 0.55)));
                        }
                        let pk = peaks[i].clamp(0.0, 1.0);
                        if peak_k > 0.02 && pk > v + 0.045 && pk > 0.09 {
                            let (p0, p1) = if mirrored {
                                let half = max_h * 0.5 * pk;
                                ((0.5 - half - 0.012).clamp(0.0, 0.5), (0.5 - half + 0.012).clamp(0.0, 0.5))
                            } else {
                                let cp = (c_base + c_sign * max_h * pk).clamp(0.02, 0.98);
                                (cp - 0.012, cp + 0.012)
                            };
                            let (p0, p1) = ordered(p0, p1);
                            paint_cbar_r(window, area, vertical, s, thick * 0.78, p0, p1, round, white((0.86 * peak_k).clamp(0.0, 1.0)));
                        }
                    }
                }
                FloatingRhythmStyle::Wave => {
                    let min_hw = rp("wave.min").max(0.0);
                    let grow = rp("wave.grow").max(0.0);
                    let max_hw = rp("wave.max").max(0.001).min(0.5);
                    let glow = rp("wave.glow").max(0.0);
                    let shimmer_k = rp("wave.shimmer").max(0.0);
                    let core_k = rp("wave.core").max(0.0).min(0.9);
                    let sheen_speed = rp("wave.sheenSpeed").max(0.0);
                    let value_at = |s: f32| -> f32 {
                        let x = s.clamp(0.0, 1.0) * n as f32 - 0.5;
                        let i0 = x.floor() as i32;
                        let fr = x - i0 as f32;
                        let get = |i: i32| vals[i.clamp(0, n as i32 - 1) as usize];
                        let a = get(i0);
                        let b = get(i0 + 1);
                        a + (b - a) * (fr * fr * (3.0 - 2.0 * fr))
                    };
                    let steps = ((along / 2.0).round() as usize).clamp(32, 220);
                    let mut prev_hw = (min_hw + grow * value_at(0.0)).min(max_hw);
                    for i in 1..=steps {
                        let s1 = i as f32 / steps as f32;
                        let s0 = (i - 1) as f32 / steps as f32;
                        let hw1 = (min_hw + grow * value_at(s1)).min(max_hw);
                        let hw = (prev_hw + hw1) * 0.5;
                        let mid = (s0 + s1) * 0.5;
                        let c = col_at(mid);
                        let (gs0, gs1) = (s0, (s1 + 0.003).min(1.0));
                        if glow > 0.01 {
                            let gw = (hw * (1.0 + 0.40 * glow) + 0.02 * glow).min(0.5);
                            window.paint_quad(fill(
                                axis_rect(area, vertical, gs0, gs1, (0.5 - gw).max(0.0), (0.5 + gw).min(1.0)),
                                Hsla { a: (0.15 * glow).clamp(0.0, 0.55), ..c },
                            ));
                        }
                        window.paint_quad(fill(
                            axis_rect(area, vertical, gs0, gs1, (0.5 - hw).max(0.0), (0.5 + hw).min(1.0)),
                            Hsla { a: 0.95, ..c },
                        ));
                        if core_k > 0.01 {
                            let cw = hw * core_k;
                            let shimmer = 0.5 + 0.5 * (mid * std::f32::consts::TAU * 2.2 - time * 3.2 * speed.max(1.0) * sheen_speed).sin();
                            window.paint_quad(fill(
                                axis_rect(area, vertical, gs0, gs1, (0.5 - cw).max(0.0), (0.5 + cw).min(1.0)),
                                white(((0.10 + 0.55 * shimmer_k) * (0.4 + 0.6 * shimmer)).clamp(0.0, 0.95)),
                            ));
                        }
                        prev_hw = hw1;
                    }
                }
                FloatingRhythmStyle::Dots => {
                    // Bead chain: rectangular stems (roundness adjustable) with
                    // configurable bead shapes on top and a falling peak bead.
                    let gap_px = rp("dots.gap").max(0.0).min(slot * 0.80);
                    let usable_slot = (slot - gap_px).max(0.8);
                    let r_cap = (f32::from(area.size.width.min(area.size.height)) * 0.42).max(1.4);
                    let r0 = (usable_slot * rp("dots.size")).clamp(0.8, r_cap);
                    let stem_t = (usable_slot * rp("dots.stem")).clamp(0.6, usable_slot * 0.95);
                    let stem_round = rp("dots.stemRound").clamp(0.0, 1.0);
                    let shape_sel = rp("dots.beadShape").round() as i32;
                    let bead_kind = [1, 2, 4, 3][shape_sel.clamp(0, 3) as usize];
                    let glow = rp("dots.glow").max(0.0);
                    let hl = rp("dots.highlight").max(0.0);
                    let peak_k = rp("dots.peak").max(0.02);
                    let d_anchor = rp("dots.anchor").round() as i32;
                    let d_flip = d_anchor == 1;
                    let d_mirror = d_anchor == 2;
                    let d_base = if d_mirror { 0.5 } else if baseline_high ^ d_flip { 0.98 } else { 0.02 };
                    let d_sign = if d_mirror { 1.0 } else if baseline_high ^ d_flip { -1.0 } else { 1.0 };
                    let margin_c: f32 = (pad_cross / cross_sz.max(1.0)).clamp(0.04, 0.3);
                    let reach: f32 = (0.97 - margin_c * 1.4).max(0.05);
                    for i in 0..n {
                        let s = (i as f32 + 0.5) / n as f32;
                        let v = vals[i].clamp(0.0, 1.0);
                        let col = col_at(s);
                        let tip_c = d_base + d_sign * reach * v.max(0.02);
                        let (a0, a1) = if d_mirror {
                            ((0.5 - reach * v.max(0.02)).max(0.005), (0.5 + reach * v.max(0.02)).min(0.995))
                        } else {
                            ordered(d_base, tip_c)
                        };
                        paint_cbar_r(window, area, vertical, s, stem_t, a0, a1, stem_round, Hsla { a: 0.34, ..col });
                        let r = (r0 * (0.70 + 0.38 * v)).min(r_cap);
                        let mut dot_at = |cc: f32, rr: f32, c: Hsla| {
                            let (x, y) = sc_point(area, vertical, s, cc.clamp(0.0, 1.0));
                            if glow > 0.01 {
                                paint_circle_px(window, x, y, (rr * (1.0 + 0.30 * glow.min(2.0))).min(r_cap * 1.5), Hsla { a: (0.12 * glow).clamp(0.0, 0.42), ..c });
                            }
                            // Beads are tiny: the polygon count scales down with
                            // radius inside paint_circle_px so the chain is cheap.
                            paint_thumb_shape(window, x, y, vertical, rr * 1.25, rr * 2.0, bead_kind, Hsla { a: 0.98, ..c });
                            if hl > 0.01 {
                                paint_circle_px(window, x - rr * 0.28, y - rr * 0.28, rr * 0.34, white((0.55 * hl).clamp(0.0, 0.8)));
                            }
                        };
                        if d_mirror {
                            dot_at(tip_c, r, col);
                            dot_at(1.0 - tip_c, r, col);
                        } else {
                            dot_at(tip_c, r, col);
                        }
                        let pk = peaks[i].clamp(0.0, 1.0);
                        if pk > v + 0.045 && pk > 0.09 {
                            let pr = (r * peak_k).max(0.7).min(r_cap * 0.8);
                            if d_mirror {
                                dot_at(1.0 - (0.5 + reach * pk), pr, white(0.85));
                                dot_at(0.5 + reach * pk, pr, white(0.85));
                            } else {
                                let cp = d_base + d_sign * reach * pk;
                                dot_at(cp, pr, white(0.85));
                            }
                        }
                    }
                }
                FloatingRhythmStyle::Pulse => {
                    // Legacy pulse configs are migrated to Bars in `sanitize`;
                    // this arm keeps deserialised old state working as the
                    // centred (mirrored) spectrum.
                    let thick = (slot * rp("pulse.width").max(0.05)).clamp(0.8, slot * 0.92);
                    let glow = rp("pulse.glow").max(0.0);
                    let core_k = rp("pulse.core").max(0.0);
                    for i in 0..n {
                        let s = (i as f32 + 0.5) / n as f32;
                        let v = vals[i].clamp(0.0, 1.0);
                        let col = col_at(s);
                        let half = rp("pulse.center").max(0.0) + rp("pulse.reach").max(0.0) * v.max(0.02);
                        let b0 = (0.5 - half).max(0.0);
                        let b1 = (0.5 + half).min(1.0);
                        if glow > 0.01 {
                            let g = (half * (1.0 + 0.12 * glow.min(4.0))).min(0.5);
                            paint_cbar_r(window, area, vertical, s, thick * 1.6, (0.5 - g).max(0.0), (0.5 + g).min(1.0), 1.0, Hsla { a: (0.16 * glow).clamp(0.0, 0.45), ..col });
                        }
                        paint_cbar_r(window, area, vertical, s, thick, b0, b1, 1.0, Hsla { a: 0.95, ..col });
                        if core_k > 0.005 {
                            let core = (0.008 + core_k * (0.35 + 0.65 * v) * 0.6).min(0.45);
                            paint_cbar_r(window, area, vertical, s, thick * 0.70, (0.5 - core).max(0.0), (0.5 + core).min(1.0), 1.0, white(0.22));
                        }
                    }
                }
            }
        },
    )
    .size_full()
    .into_any_element()
}
fn toolbar_button<F>(
    id: &'static str,
    size: f32,
    icon: IconName,
    rotate_half: bool,
    color: Hsla,
    active: bool,
    on_click: F,
    cx: &mut Context<FloatingLyrics>,
) -> AnyElement
where
    F: Fn(&mut FloatingLyrics, &ClickEvent, &mut Window, &mut Context<FloatingLyrics>) + 'static,
{
    let icon_px = (size * 0.6).clamp(6.0, 14.0);
    let mut glyph = Icon::new(icon).size(px(icon_px)).text_color(color);
    if rotate_half {
        glyph = glyph.rotate(radians(std::f32::consts::PI));
    }
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .size(px(size))
        .flex_shrink_0()
        .rounded(px((size * 0.25).clamp(2.0, 6.0)))
        .cursor_pointer()
        .when(active, |d| d.bg(rgba(0xFFFFFF33)))
        .hover(|d| d.bg(rgba(0xFFFFFF22)))
        .child(glyph)
        .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| cx.stop_propagation()))
        .on_click(cx.listener(on_click))
        .into_any_element()
}

fn ratio_in_axis(position: Point<Pixels>, area: Bounds<Pixels>, vertical: bool) -> f32 {
    let (origin, length, value, invert) = if vertical {
        (
            f32::from(area.origin.y),
            f32::from(area.size.height),
            f32::from(position.y),
            true,
        )
    } else {
        (
            f32::from(area.origin.x),
            f32::from(area.size.width),
            f32::from(position.x),
            false,
        )
    };
    if length <= 0.0 {
        return 0.0;
    }
    let r = ((value - origin) / length).clamp(0.0, 1.0);
    // Horizontal bars grow left -> right; vertical bars grow bottom -> top,
    // so both bars share the same visual starting point.
    if invert { 1.0 - r } else { r }
}

/// A thick progress or volume bar that runs the full length of the toolbar.
/// Horizontal fills left to right; vertical fills bottom to top. Only rendered
/// (and interactive) while the toolbar is visible. Every visual style is
/// drawn natively on one canvas; hit-testing stays unchanged.
fn slider_bar(
    id: &'static str,
    kind: BarKind,
    vertical: bool,
    ratio: f32,
    style: FloatingSettings,
    fg: Hsla,
    time: f32,
    energy: f32,
    playing: bool,
    window_dragging: Rc<Cell<bool>>,
    bar_drag: Rc<RefCell<Option<BarDrag>>>,
    drag_live: Rc<RefCell<Option<DragLive>>>,
    cx: &mut Context<FloatingLyrics>,
) -> AnyElement
{
    let bounds: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::new(Cell::new(None));
    // The canvas owns visual thickness + reserved effect padding, so glows,
    // ripples, thumbs and bubbles are never clipped by the window edge.
    let thick = bar_total_cross(&style, kind);
    let b1 = bounds.clone();
    let drag_1 = bar_drag.clone();
    let live_1 = drag_live.clone();
    let ratio = ratio.clamp(0.0, 1.0);
    let bounds_for_paint = bounds.clone();
    let paint_style = style.clone();
    div()
        .id(id)
        .relative()
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .when(vertical, |d| d.h_full().w(px(thick)))
        .when(!vertical, |d| d.w_full().h(px(thick)))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                if window_dragging.get() {
                    return;
                }
                if let Some(area) = b1.get() {
                    // Capture this bar for the entire press-drag-release
                    // gesture. OS mouse capture + root handlers + ticker
                    // polling keep feeding this exact bar even when the
                    // pointer crosses the other bar, the lyrics or leaves the
                    // overlay until the button is finally released.
                    if let Some(hwnd) = window_hwnd(window) {
                        jiyin_platform::capture_floating_mouse(hwnd);
                    }
                    *drag_1.borrow_mut() = Some(BarDrag { kind, bounds: area, vertical });
                    this.gesture = None;
                    let r = ratio_in_axis(event.position, area, vertical);
                    // Store the local preview ratio immediately; the bar repaints
                    // from this live value. The player commit goes through the
                    // throttled apply_bar_drag path, not on this press.
                    *live_1.borrow_mut() = Some(DragLive {
                        kind,
                        live: r,
                        pending: r,
                        last_committed: r,
                        last_at: Instant::now(),
                        committed: false,
                        released: false,
                        released_at: None,
                    });
                    this.last_activity = Instant::now();
                    cx.notify();
                }
            }),
        )
        .child(
            canvas(
                move |area, _, _| bounds_for_paint.set(Some(area)),
                move |area, _, window, _| {
                    paint_bar(window, area, id, kind, vertical, ratio, &paint_style, fg, time, energy, playing);
                },
            )
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .size_full(),
        )
        .into_any_element()
}
/// The overlay itself: lyrics, two-state background, border, border-side
/// toolbar, full-length progress and volume bars, and the corner resize grip.
pub struct FloatingLyrics {
    app: Entity<AppView>,
    hwnd: Option<isize>,
    settings: FloatingSettings,
    hovered: bool,
    hide_at: Option<Instant>,
    /// Last moment the pointer/drag interacted with the unlocked overlay,
    /// used by the optional auto-relock countdown.
    last_activity: Instant,
    /// Monotonic clock for decorative motion (colour flow, liquid, waves).
    /// Uses wall time so effects keep moving while paused & hovered instead of
    /// freezing on a static song position.
    anim_epoch: Instant,
    last_signature: Option<(u64, bool, bool, usize, u64, i64, u32, u64)>,
    last_native: (bool, u8, f32, f32, f32, bool),
    last_raise: Instant,
    hide_hot_until: Instant,
    gesture: Option<Gesture>,
    /// Shared with the bar widgets: true while the whole window is being
    /// moved/resized from a corner or the root, so bars ignore stray moves.
    window_dragging: Rc<Cell<bool>>,
    /// Active captured progress/volume drag; rooted in FloatingLyrics so root
    /// move/up events keep updating the same bar until release.
    bar_drag: Rc<RefCell<Option<BarDrag>>>,
    /// Live drag state: local preview ratio + throttled commit bookkeeping for
    /// the active bar drag (final value flushed on release).
    drag_live: Rc<RefCell<Option<DragLive>>>,
    _ticker: Task<()>,
    _app: Subscription,
}

impl FloatingLyrics {
    pub fn new(app: Entity<AppView>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let settings = app.read(cx).settings.floating.clone();
        let observed = cx.observe(&app, |this, app, cx| {
            let next = app.read(cx).settings.floating.clone();
            // The main window notifies on every playback/animation tick. Only
            // rebuild this overlay when its own settings actually changed;
            // playback progress is driven by the ticker below, so unrelated
            // main-window repaints no longer force a full floating repaint.
            if next == this.settings {
                return;
            }
            // Arming/changing auto-relock or toggling the lock must restart the
            // idle countdown; otherwise the pre-existing idle time (accumulated
            // while the feature was off) would lock it immediately.
            if next.locked != this.settings.locked
                || next.auto_relock_seconds != this.settings.auto_relock_seconds
            {
                this.last_activity = Instant::now();
            }
            this.settings = next;
            this.apply_native(cx);
            cx.notify();
        });
        let ticker = cx.spawn(async move |this, cx| {
            let mut interval = Duration::from_millis(160);
            loop {
                let alive = this
                    .update(cx, |this, cx| {
                        this.apply_native(cx);
                        if let Some(t) = this.hide_at {
                            if Instant::now() >= t {
                                this.hide_at = None;
                                cx.notify();
                            }
                        }
                        this.poll_gesture(cx);
                        this.poll_bar_drag(cx);
                        if this.hovered || this.gesture.is_some() || this.bar_drag.borrow().is_some() || this.window_dragging.get() {
                            this.last_activity = Instant::now();
                        }
                        // Optional auto-relock: once the overlay has been left
                        // untouched for the configured seconds, lock it back to
                        // click-through without touching the saved position.
                        if !this.settings.locked
                            && this.settings.auto_relock_seconds > 0
                            && !this.hovered
                            && this.gesture.is_none()
                            && this.bar_drag.borrow().is_none()
                            && !this.window_dragging.get()
                            && this.last_activity.elapsed()
                                >= Duration::from_secs(this.settings.auto_relock_seconds as u64)
                        {
                            this.hide_at = None;
                            let app = this.app.clone();
                            let _ = app.update(cx, |view, cx| {
                                view.update_floating(cx, |s| {
                                    if s.auto_relock_seconds > 0 {
                                        s.locked = true;
                                    }
                                });
                            });
                        }
                        this.maybe_auto_size(cx);
                        let (playing, pos_ms, ready, line_count, track_hash) = {
                            let app = this.app.read(cx);
                            let snap = app.player.snapshot();
                            // 只在签名里放曲目 ID 的哈希（u64），避免每帧 format! 分配 String。
                            let track_hash = snap
                                .track
                                .as_ref()
                                .map(|t| {
                                    // 直接对 TrackId 做 Hash，不再每帧 format!/分配。
                                    use std::hash::{Hash, Hasher};
                                    let mut h = std::collections::hash_map::DefaultHasher::new();
                                    t.id.hash(&mut h);
                                    h.finish()
                                })
                                .unwrap_or(0);
                            (
                                snap.playing,
                                snap.position.as_millis() as u64,
                                snap.ready,
                                snap.lyrics.as_ref().map(|l| l.len()).unwrap_or(0),
                                track_hash,
                            )
                        };
                        let rhythm_always_on = this.settings.rhythm_enabled && playing;
                        let anim_tick = if rhythm_always_on
                            || (this.toolbar_visible()
                                && (this.settings.rhythm_enabled
                                    || this.settings.bar_style != FloatingBarStyle::Solid
                                    || this.settings.volume_style != FloatingBarStyle::Solid
                                    || this.settings.bar_beat
                                    || this.settings.bar_rhythm))
                        {
                            (std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .map(|d| d.as_millis() as u64)
                                .unwrap_or(0))
                                / 33
                        } else {
                            0
                        };
                        // 没有逐帧动画（律动/非纯色条/节拍等）且不是 Progress 连续填充时，
// 把位置量化到 100ms 再放进签名：悬浮条未悬停时仍按 60fps 轮询，
// 但只有真正变化（换行/逐字填充/进度秒跳）才重绘整窗。
                        let smooth_needed = anim_tick != 0
                            || this.settings.karaoke == FloatingKaraoke::Progress;
                        let sig_pos = if smooth_needed { pos_ms } else { pos_ms / 100 * 100 };
                        let sig = (
                            sig_pos,
                            playing,
                            ready,
                            line_count,
                            track_hash,
                            this.settings.calibration_ms,
                            this.settings.fps,
                            anim_tick,
                        );
                        if Some(sig) != this.last_signature {
                            this.last_signature = Some(sig);
                            cx.notify();
                        }
                        let fps = this.settings.fps.clamp(15, 60) as u64;
                        interval = if this.bar_drag.borrow().is_some() {
                            // Bar drag: poll at ~60 ms-free redraw rate so the
                            // live preview follows the pointer; the player seek/
                            // volume commit is still throttled in apply_bar_drag.
                            Duration::from_millis(16)
                        } else if this.gesture.is_some() {
                            Duration::from_millis(16)
                        } else if playing {
                            if smooth_needed {
                                Duration::from_millis((1000 / fps).max(16))
                            } else {
                                Duration::from_millis(100)
                            }
                        } else {
                            Duration::from_millis(160)
                        };
                    })
                    .is_ok();
                if !alive {
                    break;
                }
                cx.background_executor().timer(interval).await;
            }
        });
        Self {
            app,
            hwnd: window_hwnd(window),
            settings,
            hovered: false,
            hide_at: None,
            last_activity: Instant::now(),
            anim_epoch: Instant::now(),
            last_signature: None,
            last_native: (false, 255, 0.0, 0.0, 0.0, false),
            last_raise: Instant::now(),
            hide_hot_until: Instant::now(),
            gesture: None,
            window_dragging: Rc::new(Cell::new(false)),
            bar_drag: Rc::new(RefCell::new(None)),
            drag_live: Rc::new(RefCell::new(None)),
            _ticker: ticker,
            _app: observed,
        }
    }

    fn native_handles(&self, cx: &mut Context<Self>) -> (Option<isize>, Option<isize>) {
        let app = self.app.read(cx);
        (
            app.floating_overlay_hwnd.or(self.hwnd),
            app.floating_unlock_hwnd,
        )
    }

    fn toolbar_visible(&self) -> bool {
        if self.settings.locked {
            return false;
        }
        self.hovered
            || self.gesture.is_some()
            || self.bar_drag.borrow().is_some()
            || self.hide_at.is_some_and(|t| Instant::now() < t)
    }

    /// Applies the drag ratio. The local preview (`live`) updates on every call
    /// so the bar follows the pointer; the actual player commit (seek/volume)
    /// is throttled to ~10/s while the pointer moves. `force` (release) flushes
    /// the final exact value once. Volume updates the player + in-memory setting
    /// without saving while dragging; only the final release commit persists.
    fn apply_bar_drag(&self, drag: BarDrag, position: Point<Pixels>, force: bool, cx: &mut Context<Self>) {
        let r = ratio_in_axis(position, drag.bounds, drag.vertical).clamp(0.0, 1.0);
        let mut live = self.drag_live.borrow_mut();
        let Some(st) = live.as_mut() else {
            return;
        };
        // Always keep the local preview ratio up to date, even when the player
        // commit is throttled; the bar fills/thumbs/wave paint from `live`.
        st.live = r;
        st.pending = r;
        let due = !st.committed || st.last_at.elapsed() >= Duration::from_millis(90);
        let changed = (r - st.last_committed).abs() >= 0.012;
        if force || (due && (changed || st.pending != st.last_committed)) {
            let app = self.app.clone();
            let _ = app.update(cx, |view, cx| match drag.kind {
                BarKind::Progress => {
                    let d = view.player.snapshot().duration;
                    view.player
                        .seek(Duration::from_secs_f64(d.as_secs_f64() * r as f64));
                }
                BarKind::Volume => {
                    if force {
                        // Final release commit: persist exactly once, even if
                        // this value equals the last in-memory live preview.
                        view.set_volume_persist(r, cx);
                    } else {
                        // Live drag: player + memory only, no disk save.
                        view.player.set_volume(r);
                        view.settings.volume = r;
                    }
                }
            });
            st.last_committed = r;
            st.pending = r;
            st.last_at = Instant::now();
            st.committed = true;
        }
        // Every pointer move / poll tick repaints the overlay immediately from
        // the live ratio (do not wait for the ticker signature, which stays
        // constant while paused on a static style).
        cx.notify();
    }

    /// Live preview ratio for the given bar, or None when the snapshot already
    /// caught up (or the short post-release grace expired). Keeps the bar pinned
    /// to the pointer until the async seek/volume lands, then lets it fall back
    /// to the snapshot without bouncing back.
    fn bar_live_ratio(&self, kind: BarKind, snapshot: &jiyin_player::Snapshot) -> Option<f32> {
        let st = self.drag_live.borrow();
        let st = st.as_ref()?;
        if st.kind != kind {
            return None;
        }
        let snap = match kind {
            BarKind::Progress => {
                let d = snapshot.duration.as_secs_f64().max(0.05);
                (snapshot.position.as_secs_f64() / d) as f32
            }
            BarKind::Volume => snapshot.volume,
        };
        if (snap - st.live).abs() <= 0.02 {
            return None;
        }
        if st.released
            && st
                .released_at
                .map(|t| t.elapsed() >= Duration::from_millis(500))
                .unwrap_or(false)
        {
            return None;
        }
        Some(st.live)
    }

    /// Polls the real OS pointer while a bar drag is captured. GPUI hit testing
    /// stops delivering moves once the pointer leaves the overlay window, and a
    /// release outside would otherwise never arrive. Reading the button and
    /// cursor directly keeps the ORIGINAL bar owned by the gesture until the
    /// user actually releases the mouse, even across the other bar or outside.
    fn poll_bar_drag(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.bar_drag.borrow().as_ref().copied() else {
            return;
        };
        let down = jiyin_platform::primary_mouse_button_down();
        let local = self.bar_screen_point();
        if down {
            if let Some(pt) = local {
                self.apply_bar_drag(drag, pt, false, cx);
                self.last_activity = Instant::now();
            }
            return;
        }
        self.finish_bar_drag(local, cx);
    }

    /// Releases the captured bar drag: force-commits the final exact value once,
    /// then marks the live state released (the local preview lingers only until
    /// the snapshot catches up). The original bar keeps the gesture until release.
    fn finish_bar_drag(&mut self, position: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        let Some(drag) = self.bar_drag.borrow_mut().take() else {
            return;
        };
        jiyin_platform::release_floating_mouse();
        if let Some(pt) = position {
            self.apply_bar_drag(drag, pt, true, cx);
        }
        let mut live = self.drag_live.borrow_mut();
        if let Some(st) = live.as_mut() {
            st.released = true;
            st.released_at = Some(Instant::now());
        }
        self.last_activity = Instant::now();
        cx.notify();    }

    /// Live cursor position converted from physical screen pixels into logical
    /// coordinates relative to the overlay window (the space bar bounds use).
    fn bar_screen_point(&self) -> Option<Point<Pixels>> {
        let hwnd = self.hwnd?;
        let (cx0, cy0) = jiyin_platform::cursor_screen_pos()?;
        let (l, t, pw, _ph) = jiyin_platform::floating_window_rect(hwnd)?;
        let (_, _, lw, _lh) = jiyin_platform::floating_window_rect_logical(hwnd)?;
        if pw <= 0 || lw <= 0.0 {
            return None;
        }
        let s = lw / pw as f32;
        Some(point(px((cx0 - l) as f32 * s), px((cy0 - t) as f32 * s)))
    }

    /// While auto-size is on, keep the native window hugging the current
    /// lyrics: just the text plus the configured padding / breathing room and
    /// the reserved toolbar + bars bands on the outside.
    fn maybe_auto_size(&mut self, _cx: &mut Context<Self>) {
        // Removed: the lyric box is a fixed frame chosen by the user. Earlier
        // versions resized/moved the whole window to hug the lyrics, which made
        // the box jump around whenever a longer line appeared. Overflow is now
        // handled inside the fixed box (per-row shrink or in-row scroll).
    }
    fn apply_native(&mut self, cx: &mut Context<Self>) {
        let (overlay, unlock) = self.native_handles(cx);
        let locked = self.settings.locked;
        let level = self.settings.topmost.level();
        // Fixed centred unlock icon: 44 logical px, pinned to the centre of the
        // toolbar band (same slot as when the toolbar is visible).
        let (ax, ay) = toolbar_unlock_anchor(&self.settings);
        let key = (locked, level, ax, ay, 44.0_f32, unlock.is_some());
        let changed = self.last_native != key || overlay.is_none();
        if changed {
            self.last_native = key;
            self.last_raise = Instant::now();
            self.hide_hot_until =
                Instant::now() + if locked { Duration::from_millis(0) } else { Duration::from_millis(2500) };
            if let Some(overlay) = overlay {
                jiyin_platform::style_floating_window(overlay, locked, level);
                if let Some(unlock) = unlock {
                    jiyin_platform::style_floating_window(unlock, false, 0);
                    jiyin_platform::place_floating_hotzone(overlay, unlock, ax, ay, 44.0, locked);
                }
            }
            return;
        }
        let Some(overlay) = overlay else {
            return;
        };
        if !locked {
            if let Some(unlock) = unlock {
                // GPUI may present the freshly opened / just-rendered hot
                // window once more right after we hid it; keep it hidden for
                // a short settling window so it can never intercept clicks
                // while unlocked.
                if Instant::now() < self.hide_hot_until {
                    jiyin_platform::place_floating_hotzone(overlay, unlock, ax, ay, 44.0, false);
                }
            }
        }
        let every = match level {
            2 => Duration::from_millis(400),
            1 => Duration::from_millis(1500),
            _ => Duration::from_secs(3600),
        };
        if level > 0 && self.last_raise.elapsed() >= every {
            self.last_raise = Instant::now();
            jiyin_platform::style_floating_window(overlay, locked, level);
        }
        if locked {
            if let Some(unlock) = unlock {
                // Always re-place the unlock icon AFTER any overlay raise so
                // it stays on top of the lyrics (no z-order flicker) and glued
                // to the toolbar centre while the overlay is resized/dragged.
                jiyin_platform::place_floating_hotzone(overlay, unlock, ax, ay, 44.0, true);
            }
        }
    }

    fn begin_gesture(&mut self, kind: GestureKind, _event: &MouseDownEvent, _window: &mut Window) {
        let Some(hwnd) = self.hwnd else {
            return;
        };
        let Some(rect) = jiyin_platform::floating_window_rect(hwnd) else {
            return;
        };
        let Some(cursor) = jiyin_platform::cursor_screen_pos() else {
            return;
        };
        // Capture the pointer: resizing outward sends moves/up outside the
        // window rect, and without capture GPUI would never see them.
        jiyin_platform::capture_floating_mouse(hwnd);
        self.hide_at = None;
        self.last_activity = Instant::now();
        self.window_dragging.set(true);
        self.gesture = Some(Gesture {
            kind,
            start_cursor: cursor,
            start_rect: rect,
        });
    }

    /// Persists the native window rect after a drag/resize, converted back to
    /// logical desktop units with the window's DPI.
    fn persist_bounds(&mut self, cx: &mut Context<Self>) {
        let Some(hwnd) = self.hwnd else {
            return;
        };
        let Some((x, y, w, h)) = jiyin_platform::floating_window_rect_logical(hwnd) else {
            return;
        };
        let app = self.app.clone();
        let _ = app.update(cx, |view, cx| {
            let f = &mut view.settings.floating;
            let changed = (f.x - x).abs() > 0.5
                || (f.y - y).abs() > 0.5
                || (f.width - w).abs() > 0.5
                || (f.height - h).abs() > 0.5
                || !f.position_set;
            if changed {
                let size_changed =
                    (w - f.width).abs() > 2.0 || (h - f.height).abs() > 2.0;
                f.x = x;
                f.y = y;
                f.width = w.max(80.0);
                f.height = h.max(46.0);
                f.position_set = true;
                if size_changed {
                    // A manual corner drag switches the window to a custom
                    // size; "Reset Size" returns to hugging the lyrics. A pure
                    // move (or a stray click) keeps auto-fit active.
                    f.auto_size = false;
                }
                view.settings.save();
                cx.notify();
            }
        });
    }

    fn finish_gesture(&mut self, cx: &mut Context<Self>) {
        if self.gesture.take().is_some() {
            jiyin_platform::release_floating_mouse();
            self.window_dragging.set(false);
            self.last_activity = Instant::now();
            self.persist_bounds(cx);
            if !self.hovered && !self.settings.locked {
                self.hide_at = Some(
                    Instant::now()
                        + Duration::from_millis(self.settings.hover_hide_delay_ms as u64),
                );
            }
            cx.notify();
        }
    }

    /// Drags or resizes the frameless popup by moving the native window
    /// directly: GPUI's start_window_move/start_window_resize are no-ops on
    /// Windows, so the gesture is tracked in physical screen pixels.
    fn update_gesture(&mut self, event: &MouseMoveEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(g) = self.gesture else {
            return;
        };
        if !event.dragging() {
            self.finish_gesture(cx);
            return;
        }
        let Some((cx0, cy0)) = jiyin_platform::cursor_screen_pos() else {
            return;
        };
        let Some(hwnd) = self.hwnd else {
            return;
        };
        let dx = cx0 - g.start_cursor.0;
        let dy = cy0 - g.start_cursor.1;
        apply_floating_gesture(hwnd, g.kind, g.start_rect, dx, dy);
    }

    /// Polls the pointer while a move/resize gesture is active. GPUI hit-tests
    /// mouse moves against elements in window coordinates, so once a resize
    /// drags outside the window rect its element listeners stop firing; the
    /// ticker reads the real cursor and button state instead, keeping the
    /// gesture smooth and delivering the final bounds even outside the window.
    fn poll_gesture(&mut self, cx: &mut Context<Self>) {
        let Some(g) = self.gesture else {
            return;
        };
        if !jiyin_platform::primary_mouse_button_down() {
            self.finish_gesture(cx);
            return;
        }
        let Some((cx0, cy0)) = jiyin_platform::cursor_screen_pos() else {
            return;
        };
        let Some(hwnd) = self.hwnd else {
            return;
        };
        let dx = cx0 - g.start_cursor.0;
        let dy = cy0 - g.start_cursor.1;
        if dx == 0 && dy == 0 {
            return;
        }
        apply_floating_gesture(hwnd, g.kind, g.start_rect, dx, dy);
    }
    fn lyrics_view(&self, snapshot: &jiyin_player::Snapshot, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let f = &self.settings;
        let lang = self.app.read(cx).lang;
        let zh = lang == Language::Chinese;
        let pos_ms = (snapshot.position.as_millis() as i64 + f.calibration_ms).max(0) as u64;
        let pos = Duration::from_millis(pos_ms);
        let lines: &[Line] = snapshot.lyrics.as_ref().map(|l| l.as_slice()).unwrap_or(&[]);
        let current = jiyin_lyrics::index(lines, pos);
        let played = color(&f.played_color, f.played_opacity, [255, 255, 255, 255]);
        let unplayed = color(&f.unplayed_color, f.unplayed_opacity, [200, 208, 220, 255]);
        let translation_fg = color(&f.unplayed_color, (f.unplayed_opacity + 0.25).min(0.95), [220, 224, 232, 255]);

        if lines.is_empty() {
            let placeholder = if !snapshot.ready {
                if zh { "正在载入歌词…" } else { "Loading lyrics…" }
            } else if snapshot.track.is_some() {
                if zh { "暂无歌词" } else { "No lyrics" }
            } else if zh {
                "在 jiyin 中播放歌曲即可显示桌面歌词"
            } else {
                "Play a song in jiyin to see desktop lyrics"
            };
            let vertical = f.orientation == FloatingOrientation::Vertical;
            // 占位提示同样要参与横竖排几何与阴影：先按内容框算出能放下的字号，
            // 再统一展开成单字格，竖排逐字成列、横排逐字成行，阴影复用同一套
            // 单字格中心缩放算法。
            let tb = toolbar_metrics(f, vertical);
            let reserved = tb.thickness + bars_total(f);
            let inner_w = (f.width - if vertical { reserved } else { 0.0 }).max(20.0);
            let inner_h = (f.height - if vertical { 0.0 } else { reserved }).max(12.0);
            let eff_pad_x = f.padding_x.min((inner_w * 0.09).max(2.0)).max(0.0) + floating_shadow_extent(f);
            let eff_pad_y = f.padding_y.min((inner_h * 0.08).max(2.0)).max(0.0) + floating_shadow_extent(f);
            let content_w = (inner_w - eff_pad_x * 2.0 - 4.0).max(16.0);
            let content_h = (inner_h - eff_pad_y * 2.0 - 4.0).max(8.0);
            let base_size = (f.font_size * 0.62).max(8.0);
            let n_chars = placeholder.chars().count().max(1) as f32;
            let ls = f.letter_spacing / 100.0;
            let ph_size = if vertical {
                let denom = (n_chars * 1.12 + (n_chars - 1.0) * ls).max(1.0);
                base_size
                    .min(content_h / denom)
                    .min(content_w / 1.12)
                    .max(5.0)
            } else {
                let units = advance_units(&placeholder).max(1.0);
                let denom = (units + (n_chars - 1.0) * ls).max(0.5);
                base_size
                    .min(content_w / denom)
                    .min(content_h / 1.12)
                    .max(5.0)
            };
            let glyphs = vec![Glyph {
                text: placeholder.to_string(),
                fill: 0.0,
                adv: 0.0,
            }];
            let glyphs = expand_glyphs(glyphs, ph_size, f, window, vertical);
            return v_flex()
                .flex_1()
                .min_h_0()
                .min_w_0()
                .w_full()
                .items_center()
                .justify_center()
                .child(layered_text(&glyphs, f, ph_size, played, unplayed, vertical))
                .into_any_element();
        }

        // Keep the whole page of slot lines fixed until EVERY line on the page has
        // finished singing, then replace the page with the next N lines.
        let want = f.lines.clamp(1, 6) as usize;
        let all: Vec<usize> = lines
            .iter()
            .enumerate()
            .filter(|(_, l)| !l.text.trim().is_empty())
            .map(|(i, _)| i)
            .collect();
        let active_space = if current < 0 {
            0
        } else {
            all.iter()
                .position(|i| *i >= current as usize)
                .unwrap_or(all.len().saturating_sub(1))
        };
        // Page-turn mode (default): keep the whole page of visible lines fixed
        // until EVERY line on that page has finished singing, then swap in the
        // next N lines. Line mode (switch off) shifts one line at a time.
        let page_start = if f.lyric_page_turn {
            (active_space / want.max(1)) * want.max(1)
        } else {
            active_space
        };
        let shown: Vec<usize> = all.into_iter().skip(page_start).take(want).collect();
        if shown.is_empty() {
            return div().flex_1().into_any_element();
        }

        let vertical = f.orientation == FloatingOrientation::Vertical;

        // Auto-fit: shrink the rendered font only when the visible lines would
        // not fit the content box (long lyric lines, vertical columns, or a
        // window the user has resized down). Normal lines keep the chosen size.
        // The lyric box is the fixed baseline: the toolbar/bars/rhythm band is
        // always reserved, even while hidden, so hover never resizes/moves it.
        let tb = toolbar_metrics(f, vertical);
        let reserved = tb.thickness + bars_total(f);
        let inner_w = (f.width - if vertical { reserved } else { 0.0 }).max(20.0);
        let inner_h = (f.height - if vertical { 0.0 } else { reserved }).max(12.0);
        // In very small windows the padding shrinks first so the lyrics keep
        // as much room as possible; normal/large windows keep the configured
        // padding untouched.
        let eff_pad_x = f.padding_x.min((inner_w * 0.09).max(2.0)).max(0.0) + floating_shadow_extent(&f);
        let eff_pad_y = f.padding_y.min((inner_h * 0.08).max(2.0)).max(0.0) + floating_shadow_extent(&f);
        let content_w = (inner_w - eff_pad_x * 2.0 - 4.0).max(16.0);
        let content_h = (inner_h - eff_pad_y * 2.0 - 4.0).max(8.0);
        let fs = f.font_size.max(6.0);
        let spacing = f.letter_spacing_px(fs).max(0.0);
        let n_slots = shown.len();
        let gap = f.line_spacing_px(fs).max(0.0);
        let global_align: u8 = match f.align {
            FloatingAlign::Start => 0,
            FloatingAlign::Center => 1,
            FloatingAlign::End => 2,
        };
        let line_chars: Vec<usize> = shown
            .iter()
            .map(|i| lines[*i].text.chars().count().max(1))
            .collect();
        let line_units: Vec<f32> = shown
            .iter()
            .map(|i| {
                lines[*i]
                    .text
                    .chars()
                    .map(|c| if c.is_ascii() { 0.56 } else { 1.0 })
                    .sum::<f32>()
                    .max(1.0)
            })
            .collect();
        let raw_w_at = |i: usize, size: f32| -> f32 {
            let sp = f.letter_spacing_px(size).max(0.0);
            line_units[i] * size + sp * (line_chars[i].saturating_sub(1)) as f32
        };
        let raw_h_at = |i: usize, size: f32| -> f32 {
            let sp = f.letter_spacing_px(size).max(0.0);
            line_chars[i] as f32 * size * 1.12 + sp * (line_chars[i].saturating_sub(1)) as f32
        };
        let shrink_mode = f.lyric_fit_mode == FloatingLyricFit::Shrink;
        // THE LYRIC BOX NEVER CHANGES. Each row/column adapts on its own:
        //  • Shrink: only the row that does not fit gets a smaller font size;
        //    rows that already fit keep the chosen font size.
        //  • Scroll: the font size is kept and the overflowing row scrolls
        //    inside the fixed box over that line's own duration, at a speed
        //    derived from its own overflow distance.
        let mut sizes = vec![fs; n_slots];
        // 对照翻译会在原文之外多占一行（横排）或一列（竖排）。总高度/宽度
        // 适配必须把译文尺寸算进去，否则一个固定的窗口里译文会顶出歌词区，
        // 最下面一行（译文/注音）的阴影被窗口/裁剪边界切成一条直线。
        let trans_in_slot = |i: usize| -> bool {
            f.show_translation
                && f.translation_mode == TranslationMode::Bilingual
                && !lines[shown[i]].translation.trim().is_empty()
        };
        let slot_h = |i: usize, s: f32| -> f32 {
            let t = if trans_in_slot(i) { ((s * 0.55).max(8.0)) * 1.12 + 2.0 } else { 0.0 };
            s * 1.20 + t
        };
        let slot_w = |i: usize, s: f32| -> f32 {
            let t = if trans_in_slot(i) { ((s * 0.5).max(8.0)) * 1.12 + 3.0 } else { 0.0 };
            s * 1.12 + t
        };
        if !vertical {
            if shrink_mode {
                for i in 0..n_slots {
                    let w = raw_w_at(i, fs);
                    if w > content_w {
                        sizes[i] = (fs * content_w / w).max(5.0);
                    }
                }
            }
            let total_h: f32 = (0..n_slots).map(|i| slot_h(i, sizes[i])).sum::<f32>()
                + gap * (n_slots.saturating_sub(1)) as f32;
            if total_h > content_h {
                let avail = (content_h - gap * (n_slots.saturating_sub(1)) as f32).max(8.0);
                let natural: f32 = (0..n_slots).map(|i| slot_h(i, sizes[i])).sum::<f32>().max(1.0);
                let k = avail / natural;
                for s in &mut sizes {
                    *s = (*s * k).max(4.0);
                }
            }
        } else {
            if shrink_mode {
                for i in 0..n_slots {
                    let h = raw_h_at(i, fs);
                    if h > content_h {
                        sizes[i] = (fs * content_h / h).max(5.0);
                    }
                }
            }
            let total_w: f32 = (0..n_slots).map(|i| slot_w(i, sizes[i])).sum::<f32>()
                + gap * (n_slots.saturating_sub(1)) as f32;
            if total_w > content_w {
                let avail = (content_w - gap * (n_slots.saturating_sub(1)) as f32).max(8.0);
                let natural: f32 = (0..n_slots).map(|i| slot_w(i, sizes[i])).sum::<f32>().max(1.0);
                let k = avail / natural;
                for s in &mut sizes {
                    *s = (*s * k).max(4.0);
                }
            }
        }

        // 行距/列距按实际渲染字号计算（百分比），自适应缩字后仍保持比例。
        let gap = f
            .line_spacing_px(sizes.iter().copied().sum::<f32>() / n_slots.max(1) as f32)
            .max(0.0);
        let mut slots: Vec<AnyElement> = Vec::with_capacity(want);
        for (slot_index, line_index) in shown.iter().enumerate() {
            let line = &lines[*line_index];
            let active = current >= 0 && *line_index == current as usize;
            // Already sung lines (before the current one) keep the played
            // highlight by default; when the setting is on they instead take
            // the configured `read_prev_color` text colour (no veil).
            let read = current >= 0 && *line_index < current as usize;
            let has_translation = f.show_translation && !line.translation.trim().is_empty();
            let replace = has_translation && f.translation_mode == TranslationMode::Replace;
            let line_size = sizes[slot_index];
            let (off_x, off_y) = f.slot_offset_px(slot_index, line_size);
            let mut glyphs = glyphs_for_line(
                line,
                pos,
                active,
                f.karaoke,
                f.karaoke_fallback,
                vertical,
                replace.then_some(line.translation.trim()),
            );
            if read {
                for g in glyphs.iter_mut() {
                    g.fill = 1.0;
                }
            }
            // 统一成单字格并实测每个字的自然宽度（主文字与阴影同一几何）。
            let glyphs = expand_glyphs(glyphs, line_size, f, window, vertical);
            // Already-finished lines keep the played highlight by default. When
            // `dim_read_lines` is on they use the configured `read_prev_color`
            // text colour instead (no covering veil; shadow/stroke keep stacking
            // on their own colours).
            let read_fg = color(&f.read_prev_color, 1.0, [255, 255, 255, 255]);
            let main_fg = if read && f.dim_read_lines { read_fg } else { played };
            let main = layered_text(&glyphs, f, line_size, main_fg, unplayed, vertical);
            // 竖排时主歌词是一列，翻译也必须是竖列、并排放在主列旁边；
            // 横排时翻译在主句下方。之前无论方向都塞进 v_flex 且传 false，
            // 导致竖排下翻译被横着排成一行。
            let mut trans: Option<AnyElement> = None;
            if has_translation && !replace {
                let raw_tr = line.translation.trim();
                let smooth = f.karaoke == FloatingKaraoke::Progress;
                let whole_line = f.karaoke == FloatingKaraoke::Line
                    || (f.karaoke == FloatingKaraoke::Even
                        && f.karaoke_fallback == FloatingKaraokeFallback::Line);
                let fraction: f32 = if read {
                    1.0
                } else if active && pos >= line.at {
                    let total = line.end.saturating_sub(line.at).as_secs_f64().max(0.05);
                    ((pos.saturating_sub(line.at).as_secs_f64() / total).clamp(0.0, 1.0)) as f32
                } else {
                    0.0
                };
                // 进度严格跟随原句卡拉OK模式：
                //  · 进度条式（Progress）：平滑连续填充（横排整句从左到右裁切，
                //    竖排逐字平滑推进，与主歌词同一算法）；
                //  · 整行（Line / Even+行兜底）：整句同时变色，不做逐字跳动；
                //  · 逐字（Even）：按原句比例离散逐字点亮。
                let tr_ratio = if whole_line { fraction.max(if fraction > 0.0 { 1.0 } else { 0.0 }) } else { fraction };
                let fill_for = |i: usize, n: usize| -> f32 {
                    if whole_line {
                        if tr_ratio > 0.0 { 1.0 } else { 0.0 }
                    } else if smooth {
                        (tr_ratio * n as f32 - i as f32).clamp(0.0, 1.0)
                    } else if tr_ratio * n as f32 > i as f32 + 1e-6 {
                        1.0
                    } else {
                        0.0
                    }
                };
                // 译文一律逐字 Glyph（横竖排都一样）：主文字和阴影共用同一组
                // 单字格，阴影必然逐字围绕自身中心缩放；进度填充规则再由
                // fill_for 按卡拉OK模式决定（Progress 平滑 / 整行 / 逐字）。
                let chars: Vec<char> = raw_tr
                    .chars()
                    .filter(|c| !vertical || !c.is_whitespace())
                    .collect();
                let n = chars.len().max(1);
                let tg: Vec<Glyph> = chars
                    .into_iter()
                    .enumerate()
                    .map(|(i, c)| Glyph {
                        text: c.to_string(),
                        fill: fill_for(i, n),
                        adv: 0.0,
                    })
                    .collect();
                let tsize = if vertical {
                    let base = (line_size * 0.5).max(8.0);
                    let n = tg.len().max(1) as f32;
                    // 竖排翻译列也不能比歌词框高：把字间距也计入总高后按可用
                    // 高度直接算上限，否则正字间距会把译文列顶出歌词框、底部
                    // 阴影/字形被窗口裁剪。
                    let text_h = content_h / (1.0 + spacing.max(0.0) * (n - 1.0) / (n * 1.12));
                    let fit_h = text_h.max(8.0) / (n * 1.12);
                    base.min(fit_h).max(5.0)
                } else {
                    (line_size * 0.55).max(8.0)
                };
                let tg = expand_glyphs(tg, tsize, f, window, vertical);
                // 颜色开关：开 = 跟原句一致（播放色/未播放色/已读上一句色，
                // 且随进度填充）；关 = 固定译文色。
                let tr_fg = if read && f.dim_read_lines { read_fg } else { translation_fg };
                let (tr_played, tr_unplayed) = if f.translation_follow_colors {
                    (main_fg, unplayed)
                } else {
                    (tr_fg, tr_fg)
                };
                trans = Some(layered_text(&tg, f, tsize, tr_played, tr_unplayed, vertical));
            }
            let mut stack = if vertical {
                // 竖排：主列与译文列并排，按设置对齐两者的顶部/居中/底部。
                let mut row = h_flex().gap(px(3.0)).child(main);
                row = match f.translation_align {
                    crate::settings::TranslationAlign::Top => row.items_start(),
                    crate::settings::TranslationAlign::Bottom => row.items_end(),
                    crate::settings::TranslationAlign::Center => row.items_center(),
                };
                row
            } else {
                v_flex().items_center().gap(px(1.0)).child(main)
            };
            if let Some(tr) = trans {
                stack = stack.child(tr);
            }
            let stack_el: AnyElement = stack.into_any_element();

            // Per-line progress inside its own line duration, used by Scroll.
            let line_dur = lines
                .get(line_index + 1)
                .map(|nx| nx.at.saturating_sub(line.at))
                .unwrap_or_else(|| snapshot.duration.saturating_sub(line.at));
            let dur_ms = (line_dur.as_millis() as f32).max(500.0);
            let line_elapsed = pos.saturating_sub(line.at).as_millis() as f32;
            let line_prog = (line_elapsed / dur_ms).clamp(0.0, 1.0);

            // Scroll mode wraps an overflowing row in a fixed-size viewport and slides
            // the content from its first glyph to its last glyph. 滚动是兜底：
            // 沿滚动轴的槽位偏移被忽略（偏移只会把开头的字裁掉、叠加后永远看不全），
            // 保证先完整看到第一个字，再一路滚到最后一个字。
            // 只有横排滚动兜底才需要真实整形宽度；缩放模式/竖排不调用整形，
            // 避免每帧无谓的文本测量开销（结果带 512 条缓存）。
            let line_w = if !vertical && !shrink_mode {
                measure_line_width(&line.text, line_size, spacing, f, window)
                    .max(raw_w_at(slot_index, line_size))
            } else {
                raw_w_at(slot_index, line_size)
            };
            let h_scroll = !vertical && !shrink_mode && line_w > content_w + 0.5;
            let v_scroll = vertical && !shrink_mode && raw_h_at(slot_index, line_size) > content_h + 0.5;
            let clip_ext = floating_shadow_extent(&f).max(1.0);
            let mut content: AnyElement = if h_scroll {
                let overflow = (line_w - content_w).max(0.0);
                // 兜底优先级最高：正在唱的行从首字完整可见滚到末字完整可见；
                // 唱完的上一句停在末尾（让整句最后一个字保持完整可见），而不是弹回开头。
                let slide = if active {
                    overflow * line_prog
                } else if read {
                    overflow
                } else {
                    0.0
                };
                // overflow_hidden 会同时裁剪两轴：给垂直方向留出阴影外扩的
                // padding（负 margin 抵消布局占位），避免横排译文/正文的上下
                // 阴影被滚动视口切成一条直线。
                div()
                    .w(px(content_w))
                    .overflow_hidden()
                    .py(px(clip_ext))
                    .my(px(-clip_ext))
                    .flex_shrink_0()
                    .child(div().relative().left(px(-slide)).flex_shrink_0().child(stack_el))
                    .into_any_element()
            } else if v_scroll {
                let overflow = raw_h_at(slot_index, line_size) - content_h;
                let slide = if active {
                    overflow * line_prog
                } else if read {
                    overflow
                } else {
                    0.0
                };
                // 竖排滚动只应裁剪上下方向：左右留出阴影外扩 padding，避免
                // 主列/译文列两侧的阴影与字形被视口边缘裁断、看起来撞在相邻列上。
                div()
                    .h(px(content_h))
                    .overflow_hidden()
                    .px(px(clip_ext))
                    .mx(px(-clip_ext))
                    .flex_shrink_0()
                    .child(div().relative().top(px(-slide)).flex_shrink_0().child(stack_el))
                    .into_any_element()
            } else {
                stack_el
            };
            let _ = &mut content;

            // 1) One global alignment for every slot. Per-slot X/Y offsets
            // below are applied on top of it. (Legacy `slot_aligns` values are
            // intentionally ignored so they can no longer conflict with the
            // Alignment row in settings.)
            let av = global_align;
            // Offset sign: positive = up/left, negative = down/right, so the
            // X offset is flipped against the layout's left-anchored positive axis.
            // 滚动兜底时忽略沿滚动轴的偏移，只保留横向（另一轴）偏移。
            let (slot_off_x, slot_off_y) = if h_scroll {
                (0.0, off_y)
            } else if v_scroll {
                (off_x, 0.0)
            } else {
                (off_x, off_y)
            };
            let slotted = div().relative().left(px(-slot_off_x)).top(px(-slot_off_y)).child(content);
            let aligned: AnyElement = if vertical {
                let mut col = div().h_full().flex().flex_col();
                col = match av {
                    0 => col.justify_start(),
                    2 => col.justify_end(),
                    _ => col.justify_center(),
                };
                col.child(slotted).into_any_element()
            } else {
                let mut row = div().w_full().flex().flex_row();
                row = match av {
                    0 => row.justify_start(),
                    2 => row.justify_end(),
                    _ => row.justify_center(),
                };
                row.child(slotted).into_any_element()
            };
            slots.push(aligned);
        }

        if vertical {
            h_flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .justify_center()
                .items_stretch()
                .flex_row_reverse()
                .gap(px(gap))
                .children(slots)
                .into_any_element()
        } else {
            v_flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .justify_center()
                .items_stretch()
                .gap(px(gap))
                .children(slots)
                .into_any_element()
        }
    }
}

impl Render for FloatingLyrics {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (snapshot, lang) = {
            let app = self.app.read(cx);
            (app.player.snapshot(), app.lang)
        };
        let f = self.settings.clone();
        let vertical = f.orientation == FloatingOrientation::Vertical;
        let toolbar_visible = self.toolbar_visible();
        let interactive = toolbar_visible;
        let tb = toolbar_metrics(&f, vertical);
        let bg = if interactive {
            color(&f.bg_interactive, f.bg_interactive_opacity, [0, 0, 0, 255])
        } else {
            color(&f.bg_idle, f.bg_idle_opacity, [0, 0, 0, 255])
        };
        let border = color(&f.border_color, 0.95, [255, 255, 255, 255]);
        let fg = color(&f.played_color, f.played_opacity, [255, 255, 255, 255]);
        let dim = rgba(0xFFFFFFB0).into();
        let app = self.app.clone();

        // Effective toolbar side: horizontal allows Top/Bottom, vertical
        // allows Left/Right. Progress sits next to the toolbar, volume on the
        // opposite edge; both are full-length narrow bars inside the lyrics
        // content block and never cover the lyrics.
        let side = if vertical {
            if f.toolbar_side == FloatingToolbarSide::Right {
                FloatingToolbarSide::Right
            } else {
                FloatingToolbarSide::Left
            }
        } else if f.toolbar_side == FloatingToolbarSide::Bottom {
            FloatingToolbarSide::Bottom
        } else {
            FloatingToolbarSide::Top
        };

        let lyrics = self.lyrics_view(&snapshot, window, cx);

        // ---- Toolbar: compact icon-only strip, separate layout block ------
        let toolbar: Option<AnyElement> = toolbar_visible.then(|| {
            let mut buttons: Vec<AnyElement> = Vec::with_capacity(13);
            let a = app.clone();
            buttons.push(toolbar_button(
                "floating-prev",
                tb.btn,
                IconName::Play,
                true,
                dim,
                false,
                move |_this, _, _, cx| {
                    let _ = a.update(cx, |view, _| view.player.prev());
                },
                cx,
            ));
            let playing = snapshot.playing;
            let a = app.clone();
            buttons.push(toolbar_button(
                "floating-play",
                tb.btn,
                if playing { IconName::Pause } else { IconName::Play },
                false,
                fg,
                false,
                move |_this, _, _, cx| {
                    let _ = a.update(cx, |view, _| view.player.toggle_play());
                },
                cx,
            ));
            let a = app.clone();
            buttons.push(toolbar_button(
                "floating-next",
                tb.btn,
                IconName::Play,
                false,
                dim,
                false,
                move |_this, _, _, cx| {
                    let _ = a.update(cx, |view, _| view.player.next());
                },
                cx,
            ));
            let a = app.clone();
            buttons.push(toolbar_button(
                "floating-lock",
                tb.btn,
                IconName::LockOpen,
                false,
                fg,
                false,
                move |_this, _, _, cx| {
                    let _ = a.update(cx, |view, cx| {
                        view.update_floating(cx, |s| {
                            s.locked = true;
                        })
                    });
                },
                cx,
            ));
            let a = app.clone();
            buttons.push(toolbar_button(
                "floating-close",
                tb.btn,
                IconName::X,
                false,
                dim,
                false,
                move |_this, _, _, cx| {
                    let _ = a.update(cx, |view, cx| {
                        view.update_floating(cx, |s| {
                            s.enabled = false;
                        })
                    });
                },
                cx,
            ));
            let a = app.clone();
            buttons.push(toolbar_button(
                "floating-settings",
                tb.btn,
                IconName::Settings,
                false,
                dim,
                false,
                move |_this, _, _, cx| {
                    let _ = a.update(cx, |view, cx| view.open_settings(cx));
                },
                cx,
            ));
            let a = app.clone();
            buttons.push(toolbar_button(
                "floating-translate",
                tb.btn,
                IconName::Languages,
                false,
                if f.show_translation { fg } else { dim },
                f.show_translation,
                move |_this, _, _, cx| {
                    let _ = a.update(cx, |view, cx| {
                        view.update_floating(cx, |s| {
                            s.show_translation = !s.show_translation;
                        })
                    });
                },
                cx,
            ));
            let a = app.clone();
            buttons.push(toolbar_button(
                "floating-scheme",
                tb.btn,
                IconName::Palette,
                false,
                dim,
                false,
                move |_this, _, _, cx| {
                    let _ = a.update(cx, |view, cx| {
                        view.update_floating(cx, |s| {
                            s.cycle_scheme();
                        })
                    });
                },
                cx,
            ));
            let a = app.clone();
            // Toggle horizontal/vertical layout, mirroring the settings-page
            // action: dimensions, auto-size and toolbar side follow the same
            // rules. The icon shows the current layout shape (rows / columns).
            let orient_is_vertical = f.orientation == FloatingOrientation::Vertical;
            buttons.push(toolbar_button(
                "floating-orient",
                tb.btn,
                if orient_is_vertical { IconName::Columns2 } else { IconName::Rows2 },
                false,
                dim,
                false,
                move |_this, _, _, cx| {
                    let _ = a.update(cx, |view, cx| {
                        view.update_floating(cx, |s| {
                            let new = if s.orientation == FloatingOrientation::Horizontal {
                                FloatingOrientation::Vertical
                            } else {
                                FloatingOrientation::Horizontal
                            };
                            // 横排 / 竖排各是一套独立预设，整套参数互换。
                            s.switch_orientation_profile(new);
                        })
                    });
                },
                cx,
            ));
            let a = app.clone();
            buttons.push(toolbar_button(
                "floating-font-bigger",
                tb.btn,
                IconName::AArrowUp,
                false,
                dim,
                false,
                move |_this, _, _, cx| {
                    let _ = a.update(cx, |view, cx| {
                        view.update_floating(cx, |s| s.font_size += 2.0)
                    });
                },
                cx,
            ));
            let a = app.clone();
            buttons.push(toolbar_button(
                "floating-font-smaller",
                tb.btn,
                IconName::AArrowDown,
                false,
                dim,
                false,
                move |_this, _, _, cx| {
                    let _ = a.update(cx, |view, cx| {
                        view.update_floating(cx, |s| s.font_size -= 2.0)
                    });
                },
                cx,
            ));
            let a = app.clone();
            buttons.push(toolbar_button(
                "floating-cal-fwd",
                tb.btn,
                IconName::ClockArrowUp,
                false,
                dim,
                false,
                move |_this, _, _, cx| {
                    let _ = a.update(cx, |view, cx| {
                        view.update_floating(cx, |s| s.calibration_ms += 500)
                    });
                },
                cx,
            ));
            let a = app.clone();
            buttons.push(toolbar_button(
                "floating-cal-back",
                tb.btn,
                IconName::ClockArrowDown,
                false,
                dim,
                false,
                move |_this, _, _, cx| {
                    let _ = a.update(cx, |view, cx| {
                        view.update_floating(cx, |s| s.calibration_ms -= 500)
                    });
                },
                cx,
            ));

            let per_line = tb.per_line;
            let bar_bg = rgba(0x000000B8);
            if vertical {
                let mut bar = div()
                    .id("floating-toolbar")
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_center()
                    .flex_shrink_0()
                    .h_full()
                    .w(px(tb.thickness))
                    .px(px(4.))
                    .py(px(4.))
                    .gap(px(3.))
                    .rounded(px(8.))
                    .bg(bar_bg)
                    .opacity(if toolbar_visible { 1.0 } else { 0.0 });
                let total = buttons.len();
                let mut col = v_flex().h_full().justify_center().gap(px(3.)).items_center();
                for (i, button) in buttons.into_iter().enumerate() {
                    col = col.child(button);
                    if (i + 1) % per_line == 0 || i + 1 == total {
                        bar = bar.child(col);
                        col = v_flex().h_full().justify_center().gap(px(3.)).items_center();
                    }
                }
                bar.into_any_element()
            } else {
                let mut bar = div()
                    .id("floating-toolbar")
                    .flex()
                    .flex_col()
                    .flex_shrink_0()
                    .w_full()
                    .px(px(6.))
                    .py(px(4.))
                    .gap(px(3.))
                    .rounded(px(8.))
                    .bg(bar_bg)
                    .opacity(if toolbar_visible { 1.0 } else { 0.0 });
                let total = buttons.len();
                let mut row = h_flex().w_full().h(px(tb.btn)).justify_between().items_center();
                for (i, button) in buttons.into_iter().enumerate() {
                    row = row.child(button);
                    if (i + 1) % per_line == 0 || i + 1 == total {
                        bar = bar.child(row);
                        row = h_flex().w_full().h(px(tb.btn)).justify_between().items_center();
                    }
                }
                bar.into_any_element()
            }
        });

        // ---- Rhythm strip, value bars, toolbar and lyric box -------------
        // Visible: rhythm sits outermost, then the two value bars, then the
        // toolbar, then the lyric box (same shared start on all four sides).
        // Hidden: the value bars and toolbar vanish completely; the independent
        // rhythm strip stays on and takes over the toolbar's own band, so it
        // hugs the lyric box tightly instead of disappearing.
        let total_ms = snapshot.duration.as_millis() as i64;
        let pos_ms_i = pos_ms_for(&snapshot, &f) as i64;
        let prog_ratio_snap = if total_ms > 0 {
            (pos_ms_i.clamp(0, total_ms) as f32 / total_ms as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        // While dragging (and briefly after release until the async seek/volume
        // lands), paint the bar from the local live ratio instead of the snapshot,
        // so the fill/thumb/wave follows the pointer every frame.
        let prog_ratio = self
            .bar_live_ratio(BarKind::Progress, &snapshot)
            .unwrap_or(prog_ratio_snap);
        let vol_ratio = self
            .bar_live_ratio(BarKind::Volume, &snapshot)
            .unwrap_or(snapshot.volume);
        let pos_u64 = snapshot.position.as_millis() as u64;
        let host_beat = app
            .read(cx)
            .stage_frame(crate::stage_effects::StageLayers::LYRICS_ORNAMENT)
            .map(|frame| (frame.time, frame.energy));
        // Decorative motion runs on wall time so colour flow / liquid / waves keep
    // moving even while playback is paused (and never jumps with seeks).
    let anim_time = self.anim_epoch.elapsed().as_secs_f32();
        let anim_energy = host_beat
            .map(|(_, e)| e.clamp(0.0, 1.0))
            .unwrap_or_else(|| if f.bar_beat { beat_pulse(pos_u64, snapshot.playing) } else { 0.25 });
        let (levels, levels_live) = app.read(cx).player.levels();
        let rhythm_height = f.rhythm_height.max(4.0);
        let rhythm_on = rhythm_active(&f);
        // 暂停 / 未播放时不显示律动；开始播放才出现（占位保持，布局不跳动）。
        let rhythm_show = rhythm_on && snapshot.playing;
        // The rhythm strip always nests on the toolbar side of the window, so
        // its bars must be anchored on the edge that faces the toolbar
        // (Left/Top → right/bottom baseline, Right/Bottom → left/top baseline).
        let rhythm_baseline_high =
            matches!(f.toolbar_side, FloatingToolbarSide::Left | FloatingToolbarSide::Top);
        // Live rhythm strip on its own fixed band: a `rhythm_height` wide column
        // for vertical lyrics, a `rhythm_height` tall row for horizontal.
        let strip_inner = || -> AnyElement {
            let strip = rhythm_strip(
                &f,
                vertical,
                rhythm_baseline_high,
                levels,
                levels_live,
                snapshot.playing,
                fg,
                anim_time,
                anim_energy,
            );
            if vertical {
                div().flex_shrink_0().h_full().w(px(rhythm_height)).child(strip).into_any_element()
            } else {
                div().flex_shrink_0().w_full().h(px(rhythm_height)).child(strip).into_any_element()
            }
        };

        let rhythm_slot: AnyElement = if rhythm_on {
            if toolbar_visible && rhythm_show {
                strip_inner()
            } else if vertical {
                // Reserved placeholder keeps the lyric box at exactly the same
                // size/position whether the toolbar is shown or hidden.
                div().flex_shrink_0().h_full().w(px(rhythm_height)).into_any_element()
            } else {
                div().flex_shrink_0().w_full().h(px(rhythm_height)).into_any_element()
            }
        } else {
            div().into_any_element()
        };

        let bar_strip: AnyElement = if toolbar_visible {
            let progress = slider_bar(
                "floating-progress",
                BarKind::Progress,
                vertical,
                prog_ratio,
                f.clone(),
                fg,
                anim_time,
                anim_energy,
                snapshot.playing,
                self.window_dragging.clone(),
                self.bar_drag.clone(),
                self.drag_live.clone(),
                cx,
            );
            let volume = slider_bar(
                "floating-volume",
                BarKind::Volume,
                vertical,
                vol_ratio,
                f.clone(),
                fg,
                anim_time,
                anim_energy,
                snapshot.playing,
                self.window_dragging.clone(),
                self.bar_drag.clone(),
                self.drag_live.clone(),
                cx,
            );
            if vertical {
                div()
                    .flex()
                    .flex_row()
                    .justify_center()
                    .items_center()
                    .flex_shrink_0()
                    .h_full()
                    .w(px(bar_strip(&f)))
                    .gap(px(f.bar_gap.max(0.0)))
                    .child(progress)
                    .child(volume)
                    .into_any_element()
            } else {
                div()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .flex_shrink_0()
                    .w_full()
                    .h(px(bar_strip(&f)))
                    .gap(px(f.bar_gap.max(0.0)))
                    .child(progress)
                    .child(volume)
                    .into_any_element()
            }
        } else if vertical {
            // Same width as the live bar block, fully transparent/empty.
            div().flex_shrink_0().h_full().w(px(bar_strip(&f))).into_any_element()
        } else {
            div().flex_shrink_0().w_full().h(px(bar_strip(&f))).into_any_element()
        };

        let reserved_extra = tb.thickness + bars_total(&f);
        let reserved_w = if vertical { reserved_extra } else { 0.0 };
        let reserved_h = if vertical { 0.0 } else { reserved_extra };
        let inner_w = (f.width - reserved_w).max(20.0);
        let inner_h = (f.height - reserved_h).max(12.0);
        let eff_pad_x = f.padding_x.min((inner_w * 0.09).max(2.0)).max(0.0) + floating_shadow_extent(&f);
        let eff_pad_y = f.padding_y.min((inner_h * 0.08).max(2.0)).max(0.0) + floating_shadow_extent(&f);
        let lyrics_area = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .when(vertical, |d| d.h_full())
            .when(!vertical, |d| d.w_full())
            .px(px(eff_pad_x))
            .py(px(eff_pad_y))
            .when(f.locked, |d| d.justify_center())
            .child(lyrics)
            .into_any_element();

        // Static/interactive background and border cover ONLY the lyric box.
        let content = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .when(vertical, |d| d.h_full())
            .when(!vertical, |d| d.w_full())
            .bg(bg)
            .rounded(px(f.corner_radius))
            // 不裁剪子元素：歌词阴影/描边可以超出文字盒绘制（窗口尺寸已在
            // desired_floating_size 里预留外扩边距），否则最后一行向下阴影
            // 会被圆角容器底边截断。
            .when(f.container_border && f.border_width > 0.0, |d| {
                d.border(px(f.border_width)).border_color(border)
            })
            .child(lyrics_area)
            .into_any_element();

        let toolbar_slot: AnyElement = if let Some(tb_el) = toolbar {
            tb_el
        } else if rhythm_on && rhythm_show {
            // Toolbar hidden: the rhythm strip keeps running and takes over this
            // toolbar band, hugging the lyric box edge; the outer rhythm band
            // stays an empty placeholder, so the lyric box never moves/resizes.
            let strip = strip_inner();
            if vertical {
                let wrap = div()
                    .relative()
                    .flex_shrink_0()
                    .h_full()
                    .w(px(tb.thickness))
                    .flex_row()
                    .items_center();
                // Left band: strip hugs the content on its right edge; Right band:
                // hugs the content on its left edge.
                let wrap = if side == FloatingToolbarSide::Left {
                    wrap.justify_end()
                } else {
                    wrap.justify_start()
                };
                wrap.child(strip).into_any_element()
            } else {
                let wrap = div()
                    .relative()
                    .flex_shrink_0()
                    .w_full()
                    .h(px(tb.thickness))
                    .flex_col()
                    .items_center();
                // Top band: strip hugs the content on its bottom edge; Bottom
                // band: hugs the content on its top edge.
                let wrap = if side == FloatingToolbarSide::Top {
                    wrap.justify_end()
                } else {
                    wrap.justify_start()
                };
                wrap.child(strip).into_any_element()
            }
        } else if vertical {
            // Empty slot with exactly the live toolbar's width.
            div().flex_shrink_0().h_full().w(px(tb.thickness)).into_any_element()
        } else {
            div().flex_shrink_0().w_full().h(px(tb.thickness)).into_any_element()
        };

        // Unified, individually adjustable gaps: rhythm ↔ bars/toolbar
        // (`rhythm_gap`) and bars ↔ toolbar (`toolbar_gap`). Explicit spacer
        // children keep the reserved size and the painted layout identical,
        // so groups can never overlap or drift apart.
        let spacer = |gap: f32| -> AnyElement {
            if vertical {
                div().flex_shrink_0().h_full().w(px(gap.max(0.0))).into_any_element()
            } else {
                div().flex_shrink_0().w_full().h(px(gap.max(0.0))).into_any_element()
            }
        };
        let rhythm_spacer = if rhythm_on { spacer(f.rhythm_gap) } else { div().into_any_element() };
        let mut outer = div()
            .flex()
            .size_full()
            .when(vertical, |d| d.flex_row())
            .when(!vertical, |d| d.flex_col());
        // Always use the same slot tree: when the toolbar is hidden its slots
        // are zero-paint placeholders of identical size, so the lyric box is
        // the fixed baseline and the toolbar/bars/rhythm appear beside it
        // without ever moving or resizing the lyrics.
        match side {
            FloatingToolbarSide::Top | FloatingToolbarSide::Left => {
                outer = outer
                    .child(rhythm_slot)
                    .child(rhythm_spacer)
                    .child(bar_strip)
                    .child(spacer(f.toolbar_gap))
                    .child(toolbar_slot)
                    .child(content);
            }
            FloatingToolbarSide::Bottom | FloatingToolbarSide::Right => {
                outer = outer
                    .child(content)
                    .child(toolbar_slot)
                    .child(spacer(f.toolbar_gap))
                    .child(bar_strip)
                    .child(rhythm_spacer)
                    .child(rhythm_slot);
            }
        }
        let mut root = div()
            .id("floating-lyrics-root")
            .relative()
            .size_full()
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if *hovered {
                    this.hovered = true;
                    this.hide_at = None;
                    this.last_activity = Instant::now();
                    cx.notify();
                } else {
                    this.hovered = false;
                    this.hide_at = Some(
                        Instant::now()
                            + Duration::from_millis(this.settings.hover_hide_delay_ms as u64),
                    );
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, _| {
                    if !this.settings.locked && this.bar_drag.borrow().is_none() {
                        this.begin_gesture(GestureKind::Move, event, window);
                    }
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                // A captured bar drag owns the pointer until release: moving
                // onto the lyrics or across into the other bar keeps updating
                // the original bar (clamped), never starts a window drag.
                let drag = this.bar_drag.borrow().as_ref().copied();
                if let Some(drag) = drag {
                    cx.stop_propagation();
                    this.apply_bar_drag(drag, event.position, false, cx);
                    this.last_activity = Instant::now();
                    return;
                }
                this.update_gesture(event, window, cx);
            }))
            .capture_any_mouse_up(cx.listener(|this, event: &MouseUpEvent, _window, cx| {
                if this.bar_drag.borrow().is_some() {
                    cx.stop_propagation();
                    this.finish_bar_drag(Some(event.position), cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _event: &MouseUpEvent, _window, cx| {
                    if this.bar_drag.borrow().is_none() {
                        this.finish_gesture(cx);
                    }
                }),
            )
            .child(outer);

        // Four invisible corner hotspots let the window be resized like a
        // normal Windows window from any corner (no icon to grab). Dragging
        // turns auto-fit off; "Reset Size" in settings restores hugging.
        if !f.locked {
            root = root
                .child(resize_corner("floating-resize-tl", GestureKind::ResizeTL, true, false, true, false, cx))
                .child(resize_corner("floating-resize-tr", GestureKind::ResizeTR, true, false, false, true, cx))
                .child(resize_corner("floating-resize-bl", GestureKind::ResizeBL, false, true, true, false, cx))
                .child(resize_corner("floating-resize-br", GestureKind::ResizeBR, false, true, false, true, cx));
        }
        root
    }
}

fn resize_corner(
    id: &'static str,
    kind: GestureKind,
    top: bool,
    bottom: bool,
    left: bool,
    right: bool,
    cx: &mut Context<FloatingLyrics>,
) -> AnyElement {
    div()
        .id(id)
        .absolute()
        .w(px(14.))
        .h(px(14.))
        .when(top, |d| d.top(px(0.)))
        .when(bottom, |d| d.bottom(px(0.)))
        .when(left, |d| d.left(px(0.)))
        .when(right, |d| d.right(px(0.)))
        .cursor_pointer()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                if this.settings.locked {
                    return;
                }
                cx.stop_propagation();
                this.begin_gesture(kind, event, window);
            }),
        )
        .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
            this.update_gesture(event, window, cx);
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, _event: &MouseUpEvent, _window, cx| {
                this.finish_gesture(cx);
            }),
        )
        .into_any_element()
}
fn ratio_in(position: Point<Pixels>, area: Bounds<Pixels>) -> f32 {
    let width = f32::from(area.size.width);
    if width <= 0.0 {
        return 0.0;
    }
    ((f32::from(position.x) - f32::from(area.origin.x)) / width).clamp(0.0, 1.0)
}

fn apply_floating_gesture(
    hwnd: isize,
    kind: GestureKind,
    start_rect: (i32, i32, i32, i32),
    dx: i32,
    dy: i32,
) {
    let (x0, y0, w0, h0) = start_rect;
    let min_w = 80;
    let min_h = 46;
    let (x, y, w, h) = match kind {
        GestureKind::Move => (x0 + dx, y0 + dy, w0, h0),
        GestureKind::ResizeBR => (x0, y0, (w0 + dx).max(min_w), (h0 + dy).max(min_h)),
        GestureKind::ResizeBL => {
            let w = (w0 - dx).max(min_w);
            (x0 + (w0 - w), y0, w, (h0 + dy).max(min_h))
        }
        GestureKind::ResizeTR => {
            let h = (h0 - dy).max(min_h);
            (x0, y0 + (h0 - h), (w0 + dx).max(min_w), h)
        }
        GestureKind::ResizeTL => {
            let w = (w0 - dx).max(min_w);
            let h = (h0 - dy).max(min_h);
            (x0 + (w0 - w), y0 + (h0 - h), w, h)
        }
    };
    jiyin_platform::move_floating_window(hwnd, x, y, w, h);
}
fn pos_ms_for(snapshot: &jiyin_player::Snapshot, f: &FloatingSettings) -> u64 {
    (snapshot.position.as_millis() as i64 + f.calibration_ms).max(0) as u64
}

/// The tiny unlock hotzone shown only while the overlay is locked. It is
/// invisible until the pointer enters it, then shows a lock button; clicking
/// unlocks the overlay.
pub struct FloatingUnlock {
    app: Entity<AppView>,
    hwnd: Option<isize>,
    hovered: bool,
    _app: Subscription,
}

impl FloatingUnlock {
    pub fn new(app: Entity<AppView>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let observed = cx.observe(&app, |_, _, cx| cx.notify());
        Self {
            app,
            hwnd: window_hwnd(window),
            hovered: false,
            _app: observed,
        }
    }
}

impl Render for FloatingUnlock {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (locked, bg_hex, bg_op) = {
            let f = &self.app.read(cx).settings.floating;
            (f.locked, f.bg_idle.clone(), f.bg_idle_opacity)
        };
        let app = self.app.clone();
        // The square backdrop is exactly the static (idle) background colour
        // and opacity, just big enough to sit behind the lock icon.
        let plate = color(&bg_hex, bg_op, [0, 0, 0, 255]);
        div()
            .id("floating-unlock-hotzone")
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if this.hovered != *hovered {
                    this.hovered = *hovered;
                    cx.notify();
                }
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| cx.stop_propagation()))
            .on_click(cx.listener(move |_, _, _, cx| {
                let _ = app.update(cx, |view, cx| {
                    view.update_floating(cx, |s| {
                        s.locked = false;
                    })
                });
            }))
            .when(locked && self.hovered, |d| {
                // Shown only while the pointer is near (inside the 44 px
                // hotzone); hidden otherwise. No circle, no text.
                let ink = rgba(0xFFFFFFFF);
                let shadow = rgba(0x000000C8);
                d.child(div()
                    .relative()
                    .w(px(18.))
                    .h(px(18.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(0.))
                    .bg(plate)
                    .children([(-1.5_f32, 0.0_f32), (1.5, 0.0), (0.0, -1.5), (0.0, 1.5), (1.0, 1.0)].into_iter().map(|(dx, dy)| {
                        div()
                            .absolute()
                            .left(px(dx))
                            .top(px(dy))
                            .child(Icon::new(IconName::Lock).size(px(16.)).text_color(shadow))
                    }))
                    .child(Icon::new(IconName::Lock).size(px(16.)).text_color(ink)))
            })
    }
}
// ---- AppView integration ---------------------------------------------------

pub fn startup_floating(view: &mut AppView, cx: &mut Context<AppView>) {
    if view.settings.floating.enabled {
        view.open_floating_windows(cx);
    }
}

impl AppView {
    /// Mutates the floating settings, saves them, and opens/closes/syncs the
    /// native windows as needed. Called from the overlay toolbar, hotzone and
    /// settings page so every entry point shares one path.
    pub fn toggle_floating_enabled(&mut self, cx: &mut Context<Self>) {
        self.update_floating(cx, |s| {
            s.enabled = !s.enabled;
        });
    }

    pub(crate) fn update_floating(
        &mut self,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut FloatingSettings),
    ) {
        edit(&mut self.settings.floating);
        self.settings.floating = self.settings.floating.clone().sanitized();
        self.settings.save();
        // Whole-window corner preference is global, not tied to the heavy
        // stage; apply it immediately even if the main window is currently
        // covered by the settings window.
        jiyin_platform::set_stage_round(self.main_hwnd, self.settings.floating.window_round_corners);
        if self.settings.floating.enabled {
            if self.floating_overlay.is_none() && !self.floating_opening {
                self.open_floating_windows(cx);
            } else {
                self.sync_floating_native(cx);
            }
        } else {
            self.close_floating_windows(cx);
        }
        cx.notify();
    }

    /// Puts the overlay back near the bottom-centre of the primary display.
    pub(crate) fn reset_floating_position(&mut self, cx: &mut Context<Self>) {
        let vertical = self.settings.floating.orientation == FloatingOrientation::Vertical;
        let (w, h) = (self.settings.floating.width, self.settings.floating.height);
        let (mut x, mut y) = (640.0_f32, 640.0_f32);
        if let Some(display) = cx.primary_display() {
            let b = display.visible_bounds();
            let dw = f32::from(b.size.width);
            let dh = f32::from(b.size.height);
            x = f32::from(b.origin.x) + (dw - w).max(0.0) / 2.0;
            y = f32::from(b.origin.y)
                + if vertical {
                    (dh - h - 80.0).max(20.0)
                } else {
                    (dh * 0.76).min((dh - h - 24.0).max(24.0)).max(0.0)
                };
        }
        // Position only: size is governed by auto-fit or the last corner drag.
        self.update_floating(cx, |s| {
            s.x = x;
            s.y = y;
            s.position_set = true;
        });
    }

    /// "Reset Size": turn auto-fit back on and immediately hug the lyrics
    /// again, keeping the visual centre/bottom anchored.
    pub(crate) fn reset_floating_size(&mut self, cx: &mut Context<Self>) {
        let snap = self.player.snapshot();
        self.update_floating(cx, |s| {
            s.auto_size = false;
            let (w, h) = desired_floating_size(&snap, s);
            let (w, h) = (w.max(80.0), h.max(46.0));
            if s.position_set {
                s.x -= (w - s.width) / 2.0;
                s.y -= h - s.height;
            }
            s.width = w;
            s.height = h;
        });
    }
    pub(crate) fn adjust_floating_font(&mut self, delta: f32, cx: &mut Context<Self>) {
        self.update_floating(cx, |s| s.font_size += delta);
    }

    pub(crate) fn adjust_floating_calibration(&mut self, delta_ms: i64, cx: &mut Context<Self>) {
        self.update_floating(cx, |s| s.calibration_ms += delta_ms);
    }

    pub(crate) fn open_floating_windows(&mut self, cx: &mut Context<Self>) {
        if self.floating_overlay.is_some() || self.floating_opening {
            return;
        }
        self.floating_opening = true;
        let app = cx.entity();
        cx.defer(move |cx| {
            let settings = app.read(cx).settings.floating.clone().sanitized();
            let overlay_options = overlay_options(&settings, cx);
            let hot_options = hotzone_options(&settings, cx);
            let overlay_app = app.clone();
            let hot_app = app.clone();
            let hot_hwnd_cell = Rc::new(Cell::new(None::<isize>));
            let hot_hwnd_in = hot_hwnd_cell.clone();
            let overlay_hwnd_cell = Rc::new(Cell::new(None::<isize>));
            let overlay_hwnd_in = overlay_hwnd_cell.clone();
            // Open straight through GPUI rather than `gpui_kit::open_window`:
            // that helper wraps the view in a component Root which paints an
            // opaque theme background and window border, which would hide the
            // transparent pixels this overlay relies on.
            let opened_overlay = cx.open_window(overlay_options, move |window, cx| {
                overlay_hwnd_in.set(window_hwnd(window));
                cx.new(|cx| FloatingLyrics::new(overlay_app.clone(), window, cx))
            });
            let opened_hot = cx.open_window(hot_options, move |window, cx| {
                hot_hwnd_in.set(window_hwnd(window));
                cx.new(|cx| FloatingUnlock::new(hot_app.clone(), window, cx))
            });
            cx.spawn(async move |cx| {
                let overlay = opened_overlay.await.ok();
                let hot = opened_hot.await.ok();
                let hot_hwnd = hot_hwnd_cell.get();
                let overlay_hwnd = overlay_hwnd_cell.get();
                app.update(cx, |view, cx| {
                    view.floating_opening = false;
                    if !view.settings.floating.enabled {
                        // Turned off while the windows were still opening.
                        if let Some(handle) = overlay {
                            let _ = handle.update(cx, |_, window, _| window.remove_window());
                        }
                        if let Some(handle) = hot {
                            let _ = handle.update(cx, |_, window, _| window.remove_window());
                        }
                        view.floating_overlay = None;
                        view.floating_unlock = None;
                        view.floating_overlay_hwnd = None;
                        view.floating_unlock_hwnd = None;
                        return;
                    }
                    match (overlay, hot) {
                        (Some(overlay_handle), Some(hot_handle)) => {
                            view.floating_overlay = Some(overlay_handle.into());
                            view.floating_unlock = Some(hot_handle.into());
                            view.floating_overlay_hwnd = overlay_hwnd;
                            view.floating_unlock_hwnd = hot_hwnd;
                            view.sync_floating_native(cx);
                        }
                        (overlay, hot) => {
                            if let Some(handle) = overlay {
                                let _ = handle.update(cx, |_, window, _| window.remove_window());
                            }
                            if let Some(handle) = hot {
                                let _ = handle.update(cx, |_, window, _| window.remove_window());
                            }
                        }
                    }
                });
            })
            .detach();
        });
    }
    pub(crate) fn close_floating_windows(&mut self, cx: &mut Context<Self>) {
        // 工具栏 X 的点击正发生在悬浮窗自己的事件回调里，此时该 Entity 正在被
        // update（leased），直接 handle.update(remove_window) 会失败被静默忽略，
        // 表现为点 X 没反应。失败时推迟到本次事件结束后的下一帧再移除。
        if let Some(handle) = self.floating_unlock.take() {
            if handle.update(cx, |_, window, _| window.remove_window()).is_err() {
                cx.defer(move |cx| {
                    let _ = handle.update(cx, |_, window, _| window.remove_window());
                });
            }
        }
        if let Some(handle) = self.floating_overlay.take() {
            if handle.update(cx, |_, window, _| window.remove_window()).is_err() {
                cx.defer(move |cx| {
                    let _ = handle.update(cx, |_, window, _| window.remove_window());
                });
            }
        }
        self.floating_overlay_hwnd = None;
        self.floating_unlock_hwnd = None;
    }

    pub(crate) fn sync_floating_native(&mut self, cx: &mut Context<Self>) {
        let Some(overlay) = self.floating_overlay_hwnd else {
            return;
        };
        let (locked, topmost, position_set, mut x, mut y, w, h) = {
            let f = &self.settings.floating;
            (
                f.locked,
                f.topmost.level(),
                f.position_set,
                f.x,
                f.y,
                f.width,
                f.height,
            )
        };
        jiyin_platform::style_floating_window(overlay, locked, topmost);
        // Growing the overlay (orientation switch, more lines, larger font)
        // must apply the new size and never push it off the screen, even
        // when the user has not dragged it yet (`position_set == false`).
        // Switching horizontal <-> vertical therefore always re-bounds the
        // native window, not just the inner layout.
        if let Some(display) = cx.primary_display() {
            let b = display.visible_bounds();
            let ox = f32::from(b.origin.x);
            let oy = f32::from(b.origin.y);
            let bw = f32::from(b.size.width);
            let bh = f32::from(b.size.height);
            if !position_set {
                x = ox + (bw - w).max(0.0) / 2.0;
                y = oy + (bh * 0.76).min((bh - h - 24.0).max(24.0)).max(0.0);
            }
            let cx0 = x.clamp(ox, (ox + bw - w).max(ox));
            let cy0 = y.clamp(oy, (oy + bh - h).max(oy));
            if position_set && ((cx0 - x).abs() > 0.5 || (cy0 - y).abs() > 0.5) {
                x = cx0;
                y = cy0;
                self.settings.floating.x = x;
                self.settings.floating.y = y;
                self.settings.save();
            } else {
                x = cx0;
                y = cy0;
            }
        }
        jiyin_platform::set_floating_bounds_logical(overlay, x, y, w, h);
        if let Some(unlock) = self.floating_unlock_hwnd {
            jiyin_platform::style_floating_window(unlock, false, 0);
            let (ax, ay) = toolbar_unlock_anchor(&self.settings.floating);
            jiyin_platform::place_floating_hotzone(
                overlay,
                unlock,
                ax,
                ay,
                44.0,
                locked,
            );
        }
    }
}
