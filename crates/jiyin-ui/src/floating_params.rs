//! Per-style parameter registry for the floating progress / volume bars and
//! the independent rhythm strip. Every style owns its own list of tunables
//! (numbers and optional colour overrides); the settings page renders these
//! lists verbatim and the painters read the same registry for their defaults,
//! so the UI and the renderer can never drift apart.
//!
//! `max` is a *soft* slider range: float parameters have no artificial upper
//! limit (the input box accepts any larger value). Only definition-bound
//! values (choices, counts, opacities, roundness 0..1) are hard-clamped.

use std::collections::BTreeMap;

use crate::settings::{FloatingBarStyle, FloatingRhythmStyle};

#[derive(Clone, Copy, Debug)]
pub struct ParamDef {
    pub key: &'static str,
    pub en: &'static str,
    pub zh: &'static str,
    pub min: f32,
    pub max: f32,
    pub default: f32,
    pub integer: bool,
    pub unit: &'static str,
    /// Non-empty = fixed choice buttons instead of a numeric field.
    pub options: &'static [(&'static str, &'static str)],
}

#[derive(Clone, Copy, Debug)]
pub struct ColorDef {
    pub key: &'static str,
    pub en: &'static str,
    pub zh: &'static str,
}

const NO_OPT: &[(&str, &str)] = &[];
const CURVES: &[(&str, &str)] = &[
    ("Sine", "正弦"),
    ("Pulse", "脉冲"),
    ("Triangle", "三角"),
    ("Saw", "锯齿"),
    ("Square", "方波"),
    ("Bounce", "弹跳"),
];
const ON_OFF: &[(&str, &str)] = &[("Off", "关"), ("On", "开")];
const WAVE_M3_THUMB: &[(&str, &str)] = &[
    ("Pill", "胶囊"),
    ("Circle", "圆形"),
    ("Square", "方块"),
    ("Triangle", "三角"),
    ("Diamond", "菱形"),
];
const WAVE_M2_THUMB: &[(&str, &str)] = &[
    ("Circle", "圆形"),
    ("Square", "方块"),
    ("Triangle", "三角"),
    ("Diamond", "菱形"),
    ("Pill", "胶囊"),
];
const BEAD_SHAPES: &[(&str, &str)] = &[
    ("Circle", "圆形"),
    ("Square", "方块"),
    ("Diamond", "菱形"),
    ("Triangle", "三角"),
];
const ANCHORS: &[(&str, &str)] = &[
    ("Follow Toolbar", "跟随工具条"),
    ("Opposite Side", "反向跟随"),
    ("Center (Mirror)", "居中镜像"),
];

const fn p(
    key: &'static str,
    en: &'static str,
    zh: &'static str,
    min: f32,
    max: f32,
    default: f32,
    unit: &'static str,
) -> ParamDef {
    ParamDef { key, en, zh, min, max, default, integer: false, unit, options: NO_OPT }
}

const fn pi(
    key: &'static str,
    en: &'static str,
    zh: &'static str,
    min: f32,
    max: f32,
    default: f32,
    unit: &'static str,
) -> ParamDef {
    ParamDef { key, en, zh, min, max, default, integer: true, unit, options: NO_OPT }
}

const fn po(
    key: &'static str,
    en: &'static str,
    zh: &'static str,
    default: f32,
    options: &'static [(&'static str, &'static str)],
) -> ParamDef {
    ParamDef { key, en, zh, min: 0.0, max: (options.len() - 1) as f32, default, integer: true, unit: "", options }
}

const fn c(key: &'static str, en: &'static str, zh: &'static str) -> ColorDef {
    ColorDef { key, en, zh }
}

// ─────────────────────────── bar style parameters ───────────────────────────

static SOLID_PARAMS: &[ParamDef] = &[
    p("solid.radius", "Corner Roundness", "圆角程度", 0.0, 1.0, 1.0, ""),
    p("solid.gloss", "Top Gloss", "顶部高光", 0.0, 1.0, 0.26, ""),
];

static SQUARE_PARAMS: &[ParamDef] = &[
    p("square.radius", "Corner Roundness", "圆角程度", 0.0, 1.0, 0.0, ""),
    p("square.gloss", "Top Gloss", "顶部高光", 0.0, 1.0, 0.16, ""),
    p("square.gap", "Block Gap", "方块间隙", 0.0, 200.0, 0.0, "px"),
];

static JELLY_PARAMS: &[ParamDef] = &[
    p("jelly.texture", "Liquid Blob Size (smaller = bigger blobs)", "液体团块大小（越小块越大）", 0.02, 2.0, 0.15, ""),
    pi("jelly.octaves", "Texture Layers", "纹理层数", 1.0, 4.0, 2.0, ""),
    p("jelly.quality", "HD Detail / Precision (1.0 = native HD, slower)", "高清细节 / 渲染精度（1.0 = 原生高清，可到 2.0 超采样）", 0.08, 2.0, 0.30, ""),
    p("jelly.smokeSpeed", "Flow Speed", "流动速度", 0.0, 200.0, 0.75, "x"),
    p("jelly.stir", "Roll / Turbulence", "翻滚强度", 0.0, 200.0, 1.8, ""),
    p("jelly.density", "Liquid Density", "液体浓度", 0.0, 200.0, 1.35, ""),
    p("jelly.light", "Light Falloff", "透光衰减", 0.05, 50.0, 1.0, ""),
    p("jelly.bounce", "Jelly Bounce", "果冻回弹", 0.0, 10.0, 0.55, ""),
    p("jelly.damp", "Level Damping", "液面阻尼", 0.02, 10.0, 0.7, ""),
    p("jelly.squeeze", "Squeeze Pulse", "挤压脉冲", 0.0, 5.0, 0.045, ""),
    p("jelly.corner", "Corner Radius", "容器圆角", 0.0, 400.0, 14.0, "px"),
    p("jelly.feather", "Edge Feather (soft fade)", "四周羽化（柔和过渡到透明）", 0.0, 1.0, 0.55, ""),
    p("jelly.bubbles", "Rising Bubbles", "底部上升气泡数量", 0.0, 60.0, 9.0, ""),
    p("jelly.bubbleSize", "Bubble Size", "气泡大小", 0.1, 10.0, 1.0, "x"),
    p("jelly.hueCycle", "Iridescent Multi-Colour", "多色流光（液体变色强度）", 0.0, 10.0, 1.0, "x"),
    p("jelly.bright", "Base Brightness", "底色亮度", 0.0, 20.0, 1.15, "x"),
    p("jelly.glowThick", "Waterline Glow Width", "水面辉光宽度", 0.01, 50.0, 0.3, "x"),
    p("jelly.glowBright", "Waterline Glow Brightness", "水面辉光亮度", 0.0, 50.0, 1.15, "x"),
    p("jelly.glowLeft", "Glow Behind Waterline", "水线内辉光", 0.0, 400.0, 9.0, "px"),
    p("jelly.glowRight", "Glow Ahead of Waterline", "水线外溢光", 0.0, 400.0, 1.0, "px"),
    p("jelly.glowSpill", "Glow Spill Distance", "溢光距离", 0.0, 400.0, 6.0, "px"),
];

static JELLY_COLORS: &[ColorDef] = &[
    c("jelly.top", "Liquid Top Colour", "液体上部颜色"),
    c("jelly.bottom", "Liquid Bottom Colour", "液体下部颜色"),
    c("jelly.glow", "Waterline Glow Colour", "水面辉光颜色"),
];

// Material 3 wavy slider — faithful to mahozad/wavy-slider `material3/WavySlider.kt`:
// waveLength / waveHeight / waveVelocity / waveThickness / trackThickness /
// incremental / thumbTrackGapSize / trackInsideCornerSize / drawStopIndicator,
// thumb 4 x 44 pill. Curve, bend multipliers and twist are optional extras.
static WAVE_PARAMS: &[ParamDef] = &[
    p("wave.length", "Wave Length (wavelength)", "波浪跨度（波长）", 2.0, 400.0, 20.0, "px"),
    p("wave.height", "Wave Height (crest to trough)", "波浪总高度（峰到谷）", 0.0, 300.0, 6.0, "px"),
    p("wave.velocity", "Wave Velocity (Tail direction)", "波形行进速度（向尾端）", 0.0, 4000.0, 10.0, "px/s"),
    p("wave.thickness", "Active Wave Thickness", "已播放波浪线粗细", 0.5, 200.0, 4.0, "px"),
    p("wave.trackThickness", "Inactive Track Thickness", "未播放轨道粗细", 0.0, 300.0, 16.0, "px"),
    po("wave.incremental", "Wave Progression", "波浪渐进方式", 0.0, ON_OFF),
    p("wave.gap", "Thumb-Track Gap", "滑块与轨道间隙", 0.0, 200.0, 4.0, "px"),
    p("wave.thumbW", "Thumb Width", "滑块宽度", 1.0, 200.0, 4.0, "px"),
    p("wave.thumbH", "Thumb Height", "滑块高度", 1.0, 400.0, 44.0, "px"),
    po("wave.thumbShape", "Thumb Shape", "滑块形状", 0.0, WAVE_M3_THUMB),
    p("wave.stopSize", "Stop Indicator Size", "终点指示点大小", 0.0, 120.0, 12.0, "px"),
    po("wave.showStop", "Stop Indicator", "显示终点指示点", 1.0, ON_OFF),
    po("wave.curve", "Curve Shape", "曲线形状", 0.0, CURVES),
    p("wave.ampTop", "Upper Bend Multiplier", "正向弯道倍率", -4.0, 4.0, 1.0, "x"),
    p("wave.ampBottom", "Lower Bend Multiplier", "负向弯道倍率", -4.0, 4.0, 1.0, "x"),
    p("wave.twist", "Twist / Torsion", "扭转程度", -4.0, 4.0, 0.0, ""),
];

static WAVE_COLORS: &[ColorDef] = &[
    c("wave.line", "Active Wave Colour", "已播放波浪线颜色"),
    c("wave.thumb", "Thumb Colour", "滑块颜色"),
    c("wave.track", "Inactive Track Colour", "未播放轨道颜色"),
    c("wave.stop", "Stop Indicator Colour", "终点指示点颜色"),
];

// Material 2 wavy slider — faithful to mahozad/wavy-slider `material/WavySlider.kt`:
// 4dp squiggle & track, 20dp diameter circle thumb (radius 10), 20dp wavelength,
// 6dp wave height, 10dp/s velocity, incremental false, thumb elevation.
static WAVEM2_PARAMS: &[ParamDef] = &[
    p("wavem2.length", "Wave Length (wavelength)", "波浪跨度（波长）", 2.0, 400.0, 20.0, "px"),
    p("wavem2.height", "Wave Height (crest to trough)", "波浪总高度（峰到谷）", 0.0, 300.0, 6.0, "px"),
    p("wavem2.velocity", "Wave Velocity (Tail direction)", "波形行进速度（向尾端）", 0.0, 4000.0, 10.0, "px/s"),
    p("wavem2.thickness", "Active Line Thickness", "已播放线粗细", 0.5, 200.0, 4.0, "px"),
    p("wavem2.trackThickness", "Inactive Line Thickness", "未播放线粗细", 0.0, 200.0, 4.0, "px"),
    po("wavem2.incremental", "Wave Progression", "波浪渐进方式", 0.0, ON_OFF),
    p("wavem2.thumbRadius", "Thumb Radius", "滑块半径", 1.0, 200.0, 10.0, "px"),
    po("wavem2.thumbShape", "Thumb Shape", "滑块形状", 0.0, WAVE_M2_THUMB),
    p("wavem2.elevation", "Thumb Elevation", "滑块阴影高度", 0.0, 50.0, 1.0, "px"),
    p("wavem2.ripple", "Thumb Ripple Radius", "滑块涟漪半径", 0.0, 200.0, 24.0, "px"),
    po("wavem2.curve", "Curve Shape", "曲线形状", 0.0, CURVES),
    p("wavem2.ampTop", "Upper Bend Multiplier", "正向弯道倍率", -4.0, 4.0, 1.0, "x"),
    p("wavem2.ampBottom", "Lower Bend Multiplier", "负向弯道倍率", -4.0, 4.0, 1.0, "x"),
    p("wavem2.twist", "Twist / Torsion", "扭转程度", -4.0, 4.0, 0.0, ""),
];

static WAVEM2_COLORS: &[ColorDef] = &[
    c("wavem2.line", "Active Squiggle Colour", "已播放波浪线颜色"),
    c("wavem2.thumb", "Thumb Colour", "滑块颜色"),
    c("wavem2.track", "Inactive Line Colour", "未播放线颜色"),
    c("wavem2.ripple", "Thumb Ripple Colour", "滑块涟漪颜色"),
];

static MOSAIC_PARAMS: &[ParamDef] = &[
    p("mosaic.block", "Block Size", "马赛克块大小", 1.0, 400.0, 9.0, "px"),
    p("mosaic.gap", "Block Gap", "块间隙", 0.0, 200.0, 1.5, "px"),
    pi("mosaic.rows", "Rows", "行数", 1.0, 12.0, 2.0, ""),
    p("mosaic.round", "Block Roundness", "方块圆角", 0.0, 1.0, 0.25, ""),
    po("mosaic.checker", "Checker Pattern", "棋盘挖空", 1.0, ON_OFF),
    p("mosaic.speed", "Tile Shift Speed", "方块流动速度", 0.0, 500.0, 1.0, "x"),
    p("mosaic.fade", "Depth Shading", "层次明暗", 0.0, 1.0, 0.35, ""),
];

static MOSAIC_COLORS: &[ColorDef] = &[
    c("mosaic.alt", "Alternate Tile Colour", "交替方块颜色"),
];

static SEG_PARAMS: &[ParamDef] = &[
    pi("seg.count", "Segment Count", "分段数量", 1.0, 300.0, 20.0, ""),
    p("seg.gap", "Segment Gap", "分段间距", 0.0, 2.0, 0.35, ""),
    p("seg.round", "Segment Roundness", "分段圆角", 0.0, 1.0, 1.0, ""),
    p("seg.sheen", "Travel Sheen", "流光强度", 0.0, 20.0, 0.28, ""),
    p("seg.speed", "Sheen Speed", "流光速度", 0.0, 500.0, 1.0, "x"),
];

static NEON_PARAMS: &[ParamDef] = &[
    p("neon.tube", "Tube Thickness", "灯管粗细", 0.02, 1.0, 0.42, ""),
    p("neon.halo", "Halo Spread", "光晕扩散", 0.0, 20.0, 2.6, "x"),
    p("neon.glow", "Glow Strength", "辉光强度", 0.0, 20.0, 1.0, ""),
    p("neon.core", "Hot Core Thickness", "灯芯粗细", 0.0, 1.0, 0.26, ""),
    p("neon.speed", "Breath Speed", "呼吸速度", 0.0, 500.0, 1.0, "x"),
    p("neon.pulse", "Breath Depth", "呼吸深度", 0.0, 5.0, 0.30, ""),
    p("neon.round", "Cap Roundness", "圆头程度", 0.0, 1.0, 1.0, ""),
];

static NEON_COLORS: &[ColorDef] = &[
    c("neon.a", "Neon Colour A (start)", "霓虹色 A（起点）"),
    c("neon.b", "Neon Colour B (end)", "霓虹色 B（终点）"),
    c("neon.core", "Hot Core Colour", "灯芯颜色"),
];

static BUBBLE_PARAMS: &[ParamDef] = &[
    pi("bubble.count", "Bubble Count", "气泡数量", 1.0, 300.0, 18.0, ""),
    p("bubble.size", "Bubble Size", "气泡大小", 0.1, 10.0, 1.0, "x"),
    p("bubble.speed", "Rise Speed", "上升速度", 0.0, 100.0, 1.0, "x"),
    p("bubble.wobble", "Sideways Wobble", "左右摆动", 0.0, 20.0, 1.0, "x"),
    p("bubble.opacity", "Bubble Opacity", "气泡不透明度", 0.0, 1.0, 0.95, ""),
    p("bubble.glow", "Bubble Glow", "气泡光晕", 0.0, 20.0, 0.5, ""),
];

static BUBBLE_COLORS: &[ColorDef] = &[
    c("bubble.tint", "Bubble Tint", "气泡染色"),
];

static AURORA_PARAMS: &[ParamDef] = &[
    pi("aurora.ribbons", "Light Ribbons", "流光绸带层数", 1.0, 12.0, 4.0, ""),
    p("aurora.length", "Ribbon Wavelength", "流光波长", 2.0, 600.0, 46.0, "px"),
    p("aurora.amp", "Ribbon Bend", "流光弯曲幅度", 0.0, 10.0, 0.72, "x"),
    p("aurora.thickness", "Ribbon Thickness", "流光粗细", 0.03, 2.0, 0.36, ""),
    p("aurora.glow", "Aurora Glow", "流光光晕", 0.0, 20.0, 0.85, ""),
    p("aurora.speed", "Flow Speed", "流动速度", 0.0, 4000.0, 42.0, "px/s"),
    p("aurora.twist", "Ribbon Twist", "绸带扭转", -4.0, 4.0, 0.35, ""),
    pi("aurora.sparkles", "Sparkles", "星点数量", 0.0, 120.0, 10.0, ""),
    p("aurora.sparkleSize", "Sparkle Size", "星点大小", 0.1, 20.0, 1.0, "x"),
];

static AURORA_COLORS: &[ColorDef] = &[
    c("aurora.a", "Ribbon Colour A", "流光颜色 A"),
    c("aurora.b", "Ribbon Colour B", "流光颜色 B"),
    c("aurora.c", "Ribbon Colour C", "流光颜色 C"),
];

pub fn bar_param_defs(style: FloatingBarStyle) -> &'static [ParamDef] {
    match style {
        FloatingBarStyle::Solid => SOLID_PARAMS,
        FloatingBarStyle::Square => SQUARE_PARAMS,
        FloatingBarStyle::Jelly => JELLY_PARAMS,
        FloatingBarStyle::Wave => WAVE_PARAMS,
        FloatingBarStyle::WaveM2 => WAVEM2_PARAMS,
        FloatingBarStyle::Mosaic => MOSAIC_PARAMS,
        FloatingBarStyle::Segments => SEG_PARAMS,
        FloatingBarStyle::Glow => NEON_PARAMS,
        FloatingBarStyle::Bubbles => BUBBLE_PARAMS,
        FloatingBarStyle::Aurora => AURORA_PARAMS,
    }
}

pub fn bar_color_defs(style: FloatingBarStyle) -> &'static [ColorDef] {
    match style {
        FloatingBarStyle::Solid | FloatingBarStyle::Square | FloatingBarStyle::Segments => &[],
        FloatingBarStyle::Jelly => JELLY_COLORS,
        FloatingBarStyle::Wave => WAVE_COLORS,
        FloatingBarStyle::WaveM2 => WAVEM2_COLORS,
        FloatingBarStyle::Mosaic => MOSAIC_COLORS,
        FloatingBarStyle::Glow => NEON_COLORS,
        FloatingBarStyle::Bubbles => BUBBLE_COLORS,
        FloatingBarStyle::Aurora => AURORA_COLORS,
    }
}

const BAR_STYLES: [FloatingBarStyle; 10] = [
    FloatingBarStyle::Solid,
    FloatingBarStyle::Square,
    FloatingBarStyle::Jelly,
    FloatingBarStyle::Wave,
    FloatingBarStyle::WaveM2,
    FloatingBarStyle::Mosaic,
    FloatingBarStyle::Segments,
    FloatingBarStyle::Glow,
    FloatingBarStyle::Bubbles,
    FloatingBarStyle::Aurora,
];

pub fn bar_param_def(key: &str) -> Option<&'static ParamDef> {
    BAR_STYLES.iter().flat_map(|s| bar_param_defs(*s).iter()).find(|d| d.key == key)
}

pub fn bar_color_def(key: &str) -> Option<&'static ColorDef> {
    BAR_STYLES.iter().flat_map(|s| bar_color_defs(*s).iter()).find(|d| d.key == key)
}

/// Whether the generic Speed row has any effect on this bar style.
pub fn style_uses_speed(style: FloatingBarStyle) -> bool {
    !matches!(style, FloatingBarStyle::Solid | FloatingBarStyle::Square)
}
/// Whether the generic Intensity row has any effect on this bar style.
pub fn style_uses_intensity(style: FloatingBarStyle) -> bool {
    matches!(
        style,
        FloatingBarStyle::Jelly
            | FloatingBarStyle::Glow
            | FloatingBarStyle::Aurora
            | FloatingBarStyle::Bubbles
    )
}

// ─────────────────────────── rhythm style parameters ───────────────────────────

static R_BARS_PARAMS: &[ParamDef] = &[
    po("bars.anchor", "Growth Origin", "生长方向", 0.0, ANCHORS),
    pi("bars.count", "Band Count", "音阶数量", 2.0, 160.0, 24.0, ""),
    p("bars.gap", "Band Spacing", "每阶间距", 0.0, 200.0, 2.5, "px"),
    p("bars.width", "Bar Width", "柱宽（占可用宽度比例）", 0.05, 2.0, 0.86, ""),
    p("bars.height", "Max Length / Height", "整体最大长度（起伏高度）", 0.0, 5.0, 0.94, ""),
    p("bars.round", "Bar Corner Roundness", "柱体倒角", 0.0, 1.0, 0.35, ""),
    p("bars.glow", "Halo Glow", "光晕", 0.0, 20.0, 0.35, ""),
    p("bars.highlight", "Specular Highlight", "高光带", 0.0, 10.0, 0.26, ""),
    p("bars.peak", "Peak Cap Strength", "峰值帽强度", 0.0, 10.0, 1.0, ""),
];

static R_WAVE_PARAMS: &[ParamDef] = &[
    p("wave.min", "Minimum Half Width", "最小半宽", 0.0, 2.0, 0.075, ""),
    p("wave.grow", "Spectrum Growth", "频谱起伏幅度", 0.0, 4.0, 0.385, ""),
    p("wave.max", "Maximum Half Width", "最大半宽", 0.0, 4.0, 0.47, ""),
    p("wave.glow", "Aurora Glow", "光晕", 0.0, 20.0, 0.15, ""),
    p("wave.shimmer", "Core Shimmer", "核心流光", 0.0, 5.0, 0.22, ""),
    p("wave.core", "Core Width", "核心宽度", 0.0, 2.0, 0.36, ""),
    p("wave.sheenSpeed", "Shimmer Speed", "流光速度", 0.0, 500.0, 1.0, "x"),
];

static R_DOTS_PARAMS: &[ParamDef] = &[
    po("dots.anchor", "Growth Origin", "生长方向", 0.0, ANCHORS),
    pi("dots.count", "Bead Count", "珠粒数量", 2.0, 160.0, 24.0, ""),
    p("dots.gap", "Bead Spacing", "珠粒间距", 0.0, 200.0, 2.0, "px"),
    p("dots.size", "Bead Size", "珠粒大小", 0.05, 3.0, 0.30, ""),
    p("dots.stem", "Stem Width", "细棍宽度（长方形）", 0.01, 2.0, 0.18, ""),
    p("dots.stemRound", "Stem Corner Roundness", "细棍倒角", 0.0, 1.0, 0.25, ""),
    po("dots.beadShape", "Bead Shape", "珠粒形状", 0.0, BEAD_SHAPES),
    p("dots.glow", "Halo Glow", "光晕", 0.0, 20.0, 0.16, ""),
    p("dots.highlight", "Highlight", "高光", 0.0, 10.0, 0.55, ""),
    p("dots.peak", "Peak Dot Size", "峰值小点", 0.05, 5.0, 0.42, ""),
];

static R_PULSE_PARAMS: &[ParamDef] = &[
    p("pulse.width", "Bar Width", "柱宽", 0.2, 1.0, 0.50, ""),
    p("pulse.center", "Centre Base Half Width", "中心基础半宽", 0.0, 0.2, 0.04, ""),
    p("pulse.reach", "Mirror Reach", "镜像伸展", 0.15, 0.6, 0.455, ""),
    p("pulse.glow", "Halo Glow", "光晕", 0.0, 1.0, 0.13, ""),
    p("pulse.core", "Centre Hot Core", "中心白核", 0.0, 0.3, 0.055, ""),
];

pub fn rhythm_param_defs(style: FloatingRhythmStyle) -> &'static [ParamDef] {
    match style {
        FloatingRhythmStyle::Bars => R_BARS_PARAMS,
        FloatingRhythmStyle::Wave => R_WAVE_PARAMS,
        FloatingRhythmStyle::Dots => R_DOTS_PARAMS,
        FloatingRhythmStyle::Pulse => R_PULSE_PARAMS,
    }
}

const R_STYLES: [FloatingRhythmStyle; 4] = [
    FloatingRhythmStyle::Bars,
    FloatingRhythmStyle::Wave,
    FloatingRhythmStyle::Dots,
    FloatingRhythmStyle::Pulse,
];

pub fn rhythm_param_def(key: &str) -> Option<&'static ParamDef> {
    R_STYLES.iter().flat_map(|s| rhythm_param_defs(*s).iter()).find(|d| d.key == key)
}

/// Value in force: the user's stored override, or the registry default.
pub fn pval(map: &BTreeMap<String, f32>, key: &str) -> f32 {
    if let Some(v) = map.get(key) {
        return *v;
    }
    bar_param_def(key).or_else(|| rhythm_param_def(key)).map(|d| d.default).unwrap_or(0.0)
}

/// Whether this parameter's range is a real definition bound (choices,
/// integer counts, or normalised 0..1 quantities such as opacity, roundness,
/// gloss, feather), rather than just the slider's starting scale. Hard-bounded
/// values are clamped to `max`; free floats keep their no-upper-cap behaviour.
pub fn param_is_hard_bounded(def: &ParamDef) -> bool {
    !def.options.is_empty()
        || def.integer
        || (def.min >= 0.0 && def.max <= 1.0)
}

/// Normalises a user value. Choice/integer/0..1 parameters are clamped to
/// their defined range; other floats only respect their lower bound and have
/// NO upper cap (the slider max is only a soft scale).
pub fn clamp_param(key: &str, value: f32) -> Option<f32> {
    let def = bar_param_def(key).or_else(|| rhythm_param_def(key))?;
    if !value.is_finite() {
        return Some(def.default);
    }
    let mut v = if value < def.min { def.min } else { value };
    if param_is_hard_bounded(def) && v > def.max {
        v = def.max;
    }
    if def.integer {
        v = v.round();
    }
    Some(v)
}
/// Key prefix shared by all parameters/colours of a bar style ("wave", "jelly", …).
/// Macaron default colours used when a style switches to its dedicated
/// colour source but a particular slot has not been edited yet. Kept here so
/// the settings UI and the painter share exactly the same fallbacks.
pub fn default_style_color(key: &str) -> &'static str {
    match key {
        "jelly.top" => "#FFB3C6",
        "jelly.bottom" => "#B8A1FF",
        "jelly.glow" => "#FFF1B8",
        "wave.line" => "#FF9EC4",
        "wave.thumb" => "#FFFFFF",
        "wave.track" => "#C9B6FF",
        "wave.stop" => "#8E7CFF",
        "wavem2.line" => "#FF9EC4",
        "wavem2.thumb" => "#FFFFFF",
        "wavem2.track" => "#C9B6FF",
        "wavem2.ripple" => "#FFB3C6",
        "mosaic.alt" => "#B8F2E6",
        "neon.a" => "#FF5FA2",
        "neon.b" => "#63E6FF",
        "neon.core" => "#FFFFFF",
        "bubble.tint" => "#9FE7FF",
        "aurora.a" => "#FF9EC4",
        "aurora.b" => "#A5B4FF",
        "aurora.c" => "#7FFFD4",
        _ => "",
    }
}

pub fn style_key(style: FloatingBarStyle) -> &'static str {
    match style {
        FloatingBarStyle::Solid => "solid",
        FloatingBarStyle::Square => "square",
        FloatingBarStyle::Jelly => "jelly",
        FloatingBarStyle::Wave => "wave",
        FloatingBarStyle::WaveM2 => "wavem2",
        FloatingBarStyle::Mosaic => "mosaic",
        FloatingBarStyle::Segments => "seg",
        FloatingBarStyle::Glow => "neon",
        FloatingBarStyle::Bubbles => "bubble",
        FloatingBarStyle::Aurora => "aurora",
    }
}

pub fn rhythm_style_key(style: FloatingRhythmStyle) -> &'static str {
    match style {
        FloatingRhythmStyle::Bars => "bars",
        FloatingRhythmStyle::Wave => "wave",
        FloatingRhythmStyle::Dots => "dots",
        FloatingRhythmStyle::Pulse => "pulse",
    }
}