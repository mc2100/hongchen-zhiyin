//! Geometry, layout, sizing and clamp helpers for the floating overlay.

use super::*;

pub(super) fn window_bounds_from_settings(settings: &FloatingSettings, cx: &mut App) -> Bounds<Pixels> {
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


/// Centre (in logical overlay coordinates) of the toolbar band — the exact
/// same slot the toolbar occupies when visible, even while locked/hidden.
/// The unlock hotzone is pinned here so users can always reach it by moving
/// to the toolbar's centre instead of guessing the overlay's centre.
pub(super) fn toolbar_unlock_anchor(f: &FloatingSettings) -> (f32, f32) {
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


#[derive(Clone)]
pub(super) struct Glyph {
    pub(super) text: String,
    /// 0 = unplayed, 1 = played, between = smooth progress fill.
    pub(super) fill: f32,
    /// 实测的字形自然宽度（px，按当前字号/字体）。主文字与阴影共用同一
    /// 字格几何，避免估算宽度与实际字体不一致导致阴影被挤走/累积偏移。
    pub(super) adv: f32,
}


pub(super) fn advance_units(text: &str) -> f32 {
    text.chars()
        .map(|c| if c.is_ascii() { 0.56 } else { 1.0 })
        .sum::<f32>()
}


#[allow(dead_code)]
pub(super) fn glyph_advance(text: &str, size: f32, spacing: f32, vertical: bool) -> f32 {
    let n = text.chars().count().max(1) as f32;
    if vertical {
        n * size * 1.12 + spacing * (n - 1.0)
    } else {
        advance_units(text) * size + spacing * (n - 1.0)
    }
}


pub(super) fn push_units(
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


pub(super) fn glyphs_for_line(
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


/// 标点/符号判定：仅用于竖排「符号右旋 90°」开关。字母、数字、汉字与空白
/// 永不旋转；其余 ASCII 标点、CJK 标点、全角标点与常见音乐/装饰符号视为符号。
pub(super) fn is_vertical_rotatable_symbol(c: char) -> bool {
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
pub(super) fn glyph_rotated(glyph: &Glyph, vertical: bool, settings: &FloatingSettings) -> bool {
    if !vertical || !settings.rotate_symbols {
        return false;
    }
    let mut chars = glyph.text.chars();
    matches!((chars.next(), chars.next()), (Some(c), None) if is_vertical_rotatable_symbol(c))
}


/// 实际测量一行歌词在当前字体/字号下的渲染宽度（含字间距），用于滚动兜底。
/// 之前用「每字 1em / 半角 0.56em」估算，真实字体更宽时会误判为不溢出，
/// 结果既没有滚动、又按居中对齐把首字/末字裁掉。这里按真实 shaping 宽度计算，
/// 并做小缓存避免每帧重复整形。
pub(super) fn measure_line_width(
    text: &str,
    size: f32,
    spacing: f32,
    settings: &FloatingSettings,
    window: &Window,
) -> f32 {
    thread_local! {
        static W_CACHE: RefCell<LruMap<(String, u32, u16, SharedString), f32>> =
            RefCell::new(LruMap::new(512));
    }
    let family = font_family(settings);
    let weight = settings.font_weight;
    let key = (text.to_string(), size.to_bits(), weight, family.clone());
    if let Some(w) = W_CACHE.with(|c| c.borrow_mut().get(&key).copied()) {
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
    W_CACHE.with(|c| c.borrow_mut().insert(key, w));
    w
}


pub(super) fn char_advance_cached(c: char, size: f32, settings: &FloatingSettings, window: &Window) -> f32 {
    thread_local! {
        static C_W_CACHE: RefCell<LruMap<(u32, u32, u16, SharedString), f32>> =
            RefCell::new(LruMap::new(1024));
    }
    let family = font_family(settings);
    let weight = settings.font_weight;
    let key = (c as u32, size.to_bits(), weight, family.clone());
    if let Some(w) = C_W_CACHE.with(|cache| cache.borrow_mut().get(&key).copied()) {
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
    C_W_CACHE.with(|cache| cache.borrow_mut().insert(key, w));
    w
}


/// 把一行 Glyph 统一拆成「单字符 Glyph」并写入实测字宽。
/// 横排歌词（Progress / Even / 整行）在非当前句或按词进度时可能是一个
/// 整句/整词 Glyph；主文字与阴影都必须落到完全相同的单字格上，否则阴影
/// 按估算宽度逐字摆放会与实际字体宽度累积错位（看起来被挤走、越叠越长）。
pub(super) fn expand_glyphs(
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
pub(super) fn text_row(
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


#[allow(dead_code)]
pub(super) const BAR_GAP: f32 = 3.0;

/// The two value bars are configured independently; this selects which
/// configuration the shared painter reads. The rhythm strip is the third
/// group; see [`crate::settings::BarKind`].
pub(super) use crate::settings::BarKind;


/// User-selected bar thickness in logical px. Every style honours the exact
/// value (no hidden per-style minimum that made the width field feel dead).
pub(super) fn bar_thickness_for(f: &FloatingSettings, kind: BarKind) -> f32 {
    f.bar_spec(kind).thickness.max(1.0)
}


/// Cross-axis size of the actual visual mark. Some styles have a natural
/// minimum (M3's 44 px tall handle, M2's 20 px thumb, the wave height plus line
/// thickness); the bar grows to fit instead of clipping the effect.
pub(super) fn bar_inner_cross(f: &FloatingSettings, kind: BarKind) -> f32 {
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
pub(super) fn bar_pad_for(f: &FloatingSettings, kind: BarKind) -> f32 {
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
pub(super) fn bar_total_cross(f: &FloatingSettings, kind: BarKind) -> f32 {
    bar_inner_cross(f, kind) + 2.0 * bar_pad_for(f, kind)
}


pub(super) fn bar_strip(f: &FloatingSettings) -> f32 {
    bar_total_cross(f, BarKind::Progress) + bar_total_cross(f, BarKind::Volume) + f.bar_gap.max(0.0)
}

/// Height/width of the independent rhythm visualiser strip, including the
/// unified gap that separates it from the adjacent group.
pub(super) fn rhythm_thickness(f: &FloatingSettings) -> f32 {
    if rhythm_active(f) {
        f.bar_spec(BarKind::Rhythm).thickness.max(4.0) + f.rhythm_gap.max(0.0)
    } else {
        0.0
    }
}

/// Everything reserved beside the toolbar for value bars + rhythm strip.
pub(super) fn bars_total(f: &FloatingSettings) -> f32 {
    bar_strip(f) + f.toolbar_gap.max(0.0) + rhythm_thickness(f)
}


#[derive(Clone, Copy)]
pub(super) struct ToolbarMetrics {
    pub(super) btn: f32,
    pub(super) per_line: usize,
    /// Height for a horizontal toolbar, width for a vertical toolbar.
    pub(super) thickness: f32,
}


/// Adaptive toolbar metrics: normal 24 px buttons when there is room; when the
/// window is dragged very small the buttons shrink so all 13 icons stay
/// visible, while an oversized window keeps the normal 24 px size.
pub(super) fn toolbar_metrics(f: &FloatingSettings, vertical: bool) -> ToolbarMetrics {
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


pub(super) fn visible_lyric_texts(snapshot: &jiyin_player::Snapshot, f: &FloatingSettings) -> Vec<(String, Option<String>)> {
    let lines = snapshot.lyrics.as_ref().map(|l| l.as_slice()).unwrap_or(&[]);
    let pos = Duration::from_millis(pos_ms_for(snapshot, f));
    let current = jiyin_lyrics::index(lines, pos);
    let want = f.lines.clamp(1, 6) as usize;
    let mut out: Vec<(String, Option<String>)> = Vec::with_capacity(want);
    if lines.is_empty() {
        out.push(("在红尘之音中播放歌曲即可显示桌面歌词".to_string(), None));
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
pub(super) fn floating_shadow_extent(f: &FloatingSettings) -> f32 {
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


pub(super) fn desired_floating_size(snapshot: &jiyin_player::Snapshot, f: &FloatingSettings) -> (f32, f32) {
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
        let _content_w = cols * size * 1.08 + (cols - 1.0) * gap + 2.0 * padx + 2.0 * fm + 2.0;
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
            + if has_trans { trans_tsize * 1.12 + 3.0 } else { 0.0 }
            + 2.0 * padx
            + 2.0 * fm
            + 4.0;
        let content_h = main_h.max(trans_h) + 2.0 * pady + 2.0 * fm + 4.0;
        tmp.width = content_w;
        tmp.height = content_h;
        let m = toolbar_metrics(&tmp, true);
        // Window hugs the lyric box left after reserving the always-present
        // rhythm band (it occupies the toolbar slot while the toolbar hides).
        ((content_w + if rhythm_active(f) { m.thickness.max(f.bar_spec(BarKind::Rhythm).thickness.clamp(8.0, 56.0)) } else { 0.0 }).max(80.0), content_h.max(46.0))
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
        (content_w.max(80.0), (content_h + if rhythm_active(f) { m.thickness.max(f.bar_spec(BarKind::Rhythm).thickness.clamp(8.0, 56.0)) } else { 0.0 }).max(46.0))
    }
}


/// Pixel rect inside `area` for a slice: `s` runs along the value axis
/// (always from the shared start: left -> right, or bottom -> top), `c`
/// runs across the thickness (top -> bottom, or left -> right).
pub(super) fn axis_rect(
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


/// Point inside `area` for slice coordinates: `s` runs along the long axis
/// (vertical: bottom → top, horizontal: left → right), `c` runs across it
/// (vertical: left → right, horizontal: top → bottom).
pub(super) fn sc_point(area: Bounds<Pixels>, vertical: bool, s: f32, c: f32) -> (f32, f32) {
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


pub(super) fn pos_ms_for(snapshot: &jiyin_player::Snapshot, f: &FloatingSettings) -> u64 {
    (snapshot.position.as_millis() as i64 + f.calibration_ms).max(0) as u64
}


#[cfg(test)]
mod tests {
    use super::{
        advance_units, axis_rect, glyph_advance, is_vertical_rotatable_symbol, pos_ms_for,
        push_units, sc_point,
    };
    use crate::settings::FloatingSettings;
    use gpui_kit::{point, px, size, Bounds};

    #[test]
    fn advance_units_counts_ascii_half_and_cjk_full() {
        assert!((advance_units("abc") - 3.0 * 0.56).abs() < 1e-6);
        assert!((advance_units("歌") - 1.0).abs() < 1e-6);
        assert!((advance_units("a歌") - (0.56 + 1.0)).abs() < 1e-6);
        assert_eq!(advance_units(""), 0.0);
    }

    #[test]
    fn glyph_advance_follows_orientation() {
        // Horizontal: advance units * size + one spacing between glyphs.
        let h = glyph_advance("ab", 20.0, 2.0, false);
        assert!((h - (2.0 * 0.56 * 20.0 + 2.0)).abs() < 1e-6);
        // Vertical: n * size * 1.12 + one spacing between glyphs.
        let v = glyph_advance("ab", 20.0, 2.0, true);
        assert!((v - (2.0 * 20.0 * 1.12 + 2.0)).abs() < 1e-6);
    }

    #[test]
    fn push_units_clamp_ratio_and_split_by_character() {
        // Horizontal non-split: the whole text is one glyph, fill = ratio.
        let mut raw = Vec::new();
        push_units(&mut raw, "歌词", 0.75, true, false, false);
        assert_eq!(raw.len(), 1);
        assert!((raw[0].fill - 0.75).abs() < 1e-6);

        // Vertical splits into characters and drops whitespace.
        let mut raw = Vec::new();
        push_units(&mut raw, "a b", 1.0, false, true, true);
        assert_eq!(raw.len(), 2);
        assert!(raw.iter().all(|g| g.fill == 1.0));

        // Out-of-range ratio clamps to 0..1.
        let mut raw = Vec::new();
        push_units(&mut raw, "x", 2.0, false, false, false);
        assert_eq!(raw[0].fill, 1.0);
        let mut raw = Vec::new();
        push_units(&mut raw, "x", -1.0, false, false, false);
        assert_eq!(raw[0].fill, 0.0);
    }

    #[test]
    fn rotatable_symbol_recognises_punctuation_only() {
        for c in ['a', 'Z', '5', '歌', ' '] {
            assert!(!is_vertical_rotatable_symbol(c), "{c}");
        }
        for c in [',', '.', '!', '？', '♪', '…', '—'] {
            assert!(is_vertical_rotatable_symbol(c), "{c}");
        }
    }

    #[test]
    fn axis_rect_maps_slice_coordinates_within_the_area() {
        let area = Bounds::new(point(px(0.), px(0.)), size(px(100.), px(40.)));
        let h = axis_rect(area, false, 0.2, 0.8, 0.25, 0.75);
        assert_eq!(f32::from(h.origin.x), 20.0);
        assert!((f32::from(h.size.width) - 60.4).abs() < 1e-3);
        assert_eq!(f32::from(h.origin.y), 10.0);
        assert_eq!(f32::from(h.size.height), 20.0);

        let v = axis_rect(area, true, 0.2, 0.8, 0.25, 0.75);
        assert_eq!(f32::from(v.origin.x), 25.0);
        // Vertical slices run bottom -> top: s1=0.8 leaves the top 20%.
        assert!((f32::from(v.origin.y) - 8.0).abs() < 1e-6);
        assert!((f32::from(v.size.height) - 24.4).abs() < 1e-3);

        // Out-of-range slices clamp; the mark never collapses below 0.6 px.
        let c = axis_rect(area, false, 1.5, -0.5, 0.0, 1.0);
        assert!(f32::from(c.size.width) >= 0.6);
        assert!(f32::from(c.size.height) >= 0.6);
    }

    #[test]
    fn sc_point_follows_the_slice_axis() {
        let area = Bounds::new(point(px(0.), px(0.)), size(px(100.), px(40.)));
        let (hx, hy) = sc_point(area, false, 0.5, 0.25);
        assert_eq!((hx, hy), (50.0, 10.0));
        let (vx, vy) = sc_point(area, true, 0.5, 0.25);
        assert_eq!((vx, vy), (25.0, 20.0));
    }

    #[test]
    fn pos_ms_for_adds_calibration_and_never_goes_negative() {
        let snapshot = jiyin_player::Snapshot::default();
        let mut f = FloatingSettings::default();
        f.calibration_ms = 500;
        assert_eq!(pos_ms_for(&snapshot, &f), 500);
        f.calibration_ms = -2000;
        assert_eq!(pos_ms_for(&snapshot, &f), 0);
    }
}

