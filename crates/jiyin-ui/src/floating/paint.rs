//! Drawing helpers, styles and color resolution for the floating overlay.

use super::*;

pub(super) fn color(hex: &str, opacity: f32, fallback: [u8; 4]) -> Hsla {
    let [r, g, b, a] = parse_hex_rgba(hex).unwrap_or(fallback);
    let alpha = ((a as f32 / 255.0) * opacity.clamp(0.0, 1.0) * 255.0).round() as u32;
    let packed = ((r as u32) << 24) | ((g as u32) << 16) | ((b as u32) << 8) | alpha;
    rgba(packed).into()
}


pub(super) fn font_family(settings: &FloatingSettings) -> SharedString {
    let family = settings.font_family.trim();
    if family.is_empty() {
        SharedString::from("Microsoft YaHei UI")
    } else {
        SharedString::from(family.to_string())
    }
}


pub(super) fn styled_glyph_text(text: &str, fg: Hsla, settings: &FloatingSettings, size: f32) -> Div {
    div()
        .text_size(px(size))
        .line_height(px(size * 1.12))
        .font_family(font_family(settings))
        .font_weight(FontWeight(settings.font_weight as f32))
        .text_color(fg)
        .child(text.to_string())
}


/// 用 GPUI 的字形变换把单个字符绕字格中心顺时针旋转 90°。布局仍由外层
/// 固定字格（未旋转时的实测字宽/行高）决定，因此阴影偏移、描边、进度裁剪
/// 与窗口尺寸全部继续按未旋转的原始几何识别。
pub(super) fn rotated_glyph_layer(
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
pub(super) fn glyph_layer(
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


/// The main karaoke text. Fully played/unplayed glyphs keep their natural
/// layout; partially filled glyphs (Progress mode) draw the unplayed glyph and
/// overlay a played-colour copy clipped to the current percentage.
pub(super) fn main_text_row(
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
            let _adv = glyph.adv.max(1.0);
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
pub(super) fn shadow_row(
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
pub(super) fn layered_text(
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

pub(super) fn bar_style_of(f: &FloatingSettings, kind: BarKind) -> FloatingBarStyle {
    f.bar_spec(kind).style.bar().unwrap_or_default()
}

pub(super) fn bar_speed_of(f: &FloatingSettings, kind: BarKind) -> f32 {
    f.bar_spec(kind).speed.max(0.0)
}

pub(super) fn bar_intensity_of(f: &FloatingSettings, kind: BarKind) -> f32 {
    f.bar_spec(kind).intensity.max(0.0)
}

pub(super) fn bar_mode_of(f: &FloatingSettings, kind: BarKind) -> FloatingBarColorMode {
    f.bar_spec(kind).mode
}

pub(super) fn bar_custom_of<'a>(f: &'a FloatingSettings, kind: BarKind) -> &'a str {
    f.bar_spec(kind).custom
}

pub(super) fn bar_script_of<'a>(f: &'a FloatingSettings, kind: BarKind) -> &'a str {
    f.bar_spec(kind).script
}

pub(super) fn bar_track_of(f: &FloatingSettings, kind: BarKind) -> (String, f32) {
    let (hex, op) = f.bar_spec(kind).track;
    (hex.to_string(), op)
}

pub(super) fn bar_params_of<'a>(
    f: &'a FloatingSettings,
    kind: BarKind,
) -> &'a std::collections::BTreeMap<String, f32> {
    f.bar_spec(kind).params
}

pub(super) fn bar_colors_of<'a>(
    f: &'a FloatingSettings,
    kind: BarKind,
) -> &'a std::collections::BTreeMap<String, String> {
    f.bar_spec(kind).colors
}


/// 律动是否启用：开关打开且对应律动插件包已安装（所有律动样式都是插件）。
pub(crate) fn rhythm_active(f: &FloatingSettings) -> bool {
    f.rhythm_enabled
        && crate::style_pack::is_enabled(crate::style_pack::rhythm_pack_id(
            f.bar_spec(BarKind::Rhythm).style.rhythm().unwrap_or_default(),
        ))
}

#[allow(dead_code)]
pub(super) fn hsv_rgb(h: f32, s: f32, v: f32) -> (u8, u8, u8) {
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


pub(super) fn beat_pulse(pos_ms: u64, playing: bool) -> f32 {
    if !playing {
        return 0.0;
    }
    let phase = (pos_ms % 500) as f32 / 500.0;
    (1.0 - phase).powf(2.2)
}


/// Rgb -> Hsla (GPUI keeps hue in degrees 0..360).
pub(super) fn rgb_hsla(r: u8, g: u8, b: u8, a: f32) -> Hsla {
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
pub(super) fn parse_gradient_script(script: &str) -> Vec<(f32, [u8; 3])> {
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


pub(super) fn script_color(script: &str, t: f32, alpha: f32) -> Hsla {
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
pub(super) fn styled_color_full(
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


#[allow(dead_code)]
pub(super) fn styled_color(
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

pub(super) fn shade(c: Hsla, dl: f32, da: f32) -> Hsla {
    Hsla {
        l: (c.l + dl).clamp(0.02, 0.98),
        a: (c.a * da).clamp(0.0, 1.0),
        ..c
    }
}


/// Approximate a round blob by stacked slabs, cheap enough for the overlay.
#[allow(dead_code)]
pub(super) fn paint_disc(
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


pub(super) fn paint_circle_px(window: &mut Window, cx: f32, cy: f32, r: f32, col: Hsla) {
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
pub(super) fn paint_pill(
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


/// Filled polygon from a list of pixel points.
pub(super) fn paint_poly(window: &mut Window, pts: &[(f32, f32)], col: Hsla) {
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
#[allow(dead_code)]
pub(super) fn paint_cbar(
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
pub(super) fn paint_cbar_r(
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


pub(super) fn hsl_to_rgb(h: f32, s: f32, l: f32) -> [f32; 3] {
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
pub(super) fn jelly_from_hsl(h: f32, s: f32, l: f32) -> JellyColors {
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
pub(super) fn jelly_palette(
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
pub(super) fn paint_round_box_px(window: &mut Window, x0: f32, y0: f32, x1: f32, y1: f32, r: f32, col: Hsla) {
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
pub(super) fn paint_round_slice(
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
pub(super) fn paint_round_gradient_slice(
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
pub(super) fn paint_line_px(window: &mut Window, x0: f32, y0: f32, x1: f32, y1: f32, w: f32, col: Hsla) {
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
pub(super) fn paint_stroke_polyline(window: &mut Window, pts: &[(f32, f32)], width: f32, col: Hsla) {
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
pub(super) fn paint_thumb_shape(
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
pub(super) fn paint_wave_ribbon<F: Fn(f32) -> f32>(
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
pub(super) fn curve_wave(kind: i32, p: f32) -> f32 {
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


pub(super) fn mix_hsla(a: Hsla, b: Hsla, t: f32) -> Hsla {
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
pub(super) fn paint_bar(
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
    let color_source = f.bar_spec(kind).color_source;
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
    let _lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;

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
            let _w = f32::from(area.size.width);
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
            let _end_x = span * ratio;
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
pub(super) fn rhythm_strip(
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
            let spec = settings.bar_spec(BarKind::Rhythm);
            let style = spec.style.rhythm().unwrap_or_default();
            let rp = |k: &str| -> f32 { fp::pval(spec.params, k) };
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
                spec.intensity,
                spec.speed,
                time,
                energy,
            );
            // Adjustable amplitude curve: gamma > 1 narrows quiet bands and
            // exaggerates loud ones (small becomes smaller, big becomes bigger).
            let gamma = spec.contrast.max(0.05);
            let curves = |v: f32| v.clamp(0.0, 1.0).powf(gamma);
            let vals: Vec<f32> = vals.into_iter().map(curves).collect();
            let peaks: Vec<f32> = peaks.into_iter().map(curves).collect();
            let n = vals.len().max(1);
            let mode = spec.mode;
            let speed = spec.speed.max(0.0);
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
                    spec.custom,
                    spec.script,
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
            let flip0 = match style {
                FloatingRhythmStyle::Bars => rp("bars.anchor").round() as i32 == 1,
                FloatingRhythmStyle::Dots => rp("dots.anchor").round() as i32 == 2,
                _ => false,
            };
            let (_c_base, _c_dir): (f32, f32) = if flip0 { (0.5, 1.0) } else if baseline_high { (0.98, -1.0) } else { (0.02, 1.0) };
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
