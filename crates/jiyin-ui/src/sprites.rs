//! Soft gradients for the fog, the smoke and the cover's glare: small SVGs
//! with radial gradients, made once and kept, so light falls off smoothly
//! instead of in the bands a handful of circles leaves.

use gpui_kit::{Image, ImageFormat, ImageSource};
use gpui_kit::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

fn rgb_of(color: Hsla) -> (u8, u8, u8) {
    let rgba: Rgba = color.into();
    let byte = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    (byte(rgba.r), byte(rgba.g), byte(rgba.b))
}

fn radial_svg(r: u8, g: u8, b: u8, stops: &[(f32, f32)]) -> Vec<u8> {
    let mut svg = String::with_capacity(512);
    svg.push_str(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 128 128"><defs><radialGradient id="g" cx="50%" cy="50%" r="50%">"##,
    );
    for (offset, alpha) in stops {
        svg.push_str(&format!(
            r##"<stop offset="{offset}" stop-color="rgb({r},{g},{b})" stop-opacity="{alpha}"/>"##
        ));
    }
    svg.push_str(
        r##"</radialGradient></defs><rect width="128" height="128" fill="url(#g)"/></svg>"##,
    );
    svg.into_bytes()
}

/// A soft coloured cloud: brightest in the middle, fading smoothly to
/// nothing at the edge of its square.
pub(crate) fn fog(color: Hsla) -> ImageSource {
    const FOG: [(f32, f32); 5] = [
        (0.0, 1.0),
        (0.25, 0.74),
        (0.5, 0.40),
        (0.75, 0.13),
        (1.0, 0.0),
    ];
    colored(color, 1, &FOG)
}

/// A wisp of smoke: a fuller middle and a longer, softer falloff.
pub(crate) fn smoke(color: Hsla) -> ImageSource {
    const SMOKE: [(f32, f32); 5] = [
        (0.0, 1.0),
        (0.3, 0.66),
        (0.55, 0.3),
        (0.8, 0.08),
        (1.0, 0.0),
    ];
    colored(color, 2, &SMOKE)
}

/// 四角暗角：中心完全透明，从四边到四角平滑压暗，用来遮住封面背景的
/// 裁切硬边并把任何残余的边线融进主题色里（不是只在上下做一条直线羽化）。
pub(crate) fn vignette(color: Hsla, range: f32, strength: f32) -> ImageSource {
    let (r, g, b) = rgb_of(color);
    let range_q = (range.clamp(0.0, 100.0) * 10.0).round() as u16;
    let strength_q = (strength.clamp(0.0, 100.0) * 10.0).round() as u16;
    let key = (r, g, b, range_q, strength_q);
    VIGNETTE_CACHE.with(|cache| {
        let mut map = cache.borrow_mut();
        if !map.contains_key(&key) && map.len() >= 16 {
            map.clear();
        }
        map.entry(key)
            .or_insert_with(|| {
                let r01 = range_q as f32 / 1000.0;
                let s = (strength_q as f32 / 1000.0).clamp(0.0, 1.0);
                // range 越大，暗角向中心侵入越多（透明区域越小）。
                let inner = (0.58 - 0.50 * r01).clamp(0.04, 0.58);
                let mid = inner + (1.0 - inner) * 0.45;
                let stops = [
                    (0.0, 0.0),
                    (inner, 0.0),
                    (mid, 0.30 * s),
                    (1.0, 0.94 * s),
                ];
                ImageSource::from(Arc::new(Image::from_bytes(
                    ImageFormat::Svg,
                    radial_svg(r, g, b, &stops),
                )))
            })
            .clone()
    })
}

/// A warm glow with a bright core.
pub(crate) fn glow(color: Hsla) -> ImageSource {
    const GLOW: [(f32, f32); 5] = [
        (0.0, 1.0),
        (0.22, 0.88),
        (0.5, 0.46),
        (0.78, 0.12),
        (1.0, 0.0),
    ];
    colored(color, 3, &GLOW)
}

/// Drops every soft gradient made so far, so a minimized window keeps none of
/// their GPU images while it sits in the taskbar; they are made again if
/// they are needed once the window is shown.
pub(crate) fn clear_caches() {
    COLORED_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        if !cache.is_empty() {
            cache.clear();
            cache.shrink_to_fit();
        }
    });
    VIGNETTE_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        if !cache.is_empty() {
            cache.clear();
            cache.shrink_to_fit();
        }
    });
    GLARE_SOURCE.with(|slot| {
        slot.borrow_mut().take();
    });
}

/// Gradients kept at most; a script that animates the bar colour every frame
/// would otherwise add a fresh 128px SVG texture for every colour it passes.
const MAX_COLORED: usize = 48;

fn colored(color: Hsla, kind: u8, stops: &[(f32, f32)]) -> ImageSource {
    let (r, g, b) = rgb_of(color);
    COLORED_CACHE.with(|cache| {
        let mut map = cache.borrow_mut();
        if !map.contains_key(&(kind, r, g, b)) && map.len() >= MAX_COLORED {
            map.clear();
        }
        map.entry((kind, r, g, b))
            .or_insert_with(|| {
                ImageSource::from(Arc::new(Image::from_bytes(
                    ImageFormat::Svg,
                    radial_svg(r, g, b, stops),
                )))
            })
            .clone()
    })
}

/// The cover's glare under the pointer: white, a bright core and a soft
/// gaussian falloff; the view fades it with its opacity.
pub(crate) fn glare() -> ImageSource {
    const GLARE: [(f32, f32); 6] = [
        (0.0, 1.0),
        (0.23, 1.0),
        (0.38, 0.78),
        (0.55, 0.42),
        (0.78, 0.10),
        (1.0, 0.0),
    ];
    GLARE_SOURCE.with(|slot| {
        slot.borrow_mut()
            .get_or_insert_with(|| {
                ImageSource::from(Arc::new(Image::from_bytes(
                    ImageFormat::Svg,
                    radial_svg(255, 255, 255, &GLARE),
                )))
            })
            .clone()
    })
}

thread_local! {
    static COLORED_CACHE: RefCell<HashMap<(u8, u8, u8, u8), ImageSource>> =
        RefCell::new(HashMap::new());
    static VIGNETTE_CACHE: RefCell<HashMap<(u8, u8, u8, u16, u16), ImageSource>> =
        RefCell::new(HashMap::new());
    static GLARE_SOURCE: RefCell<Option<ImageSource>> = const { RefCell::new(None) };
}