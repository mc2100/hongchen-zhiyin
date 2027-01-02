use super::*;

pub(in crate::settings_window) const FL_SLOT_X: [&str; 6] = ["slot0x", "slot1x", "slot2x", "slot3x", "slot4x", "slot5x"];

pub(in crate::settings_window) const FL_SLOT_Y: [&str; 6] = ["slot0y", "slot1y", "slot2y", "slot3y", "slot4y", "slot5y"];

/// Compact number text for settings fields: integers have no trailing .0.
pub(in crate::settings_window) fn fmt_num(v: f32) -> String {
    if !v.is_finite() {
        return "0".into();
    }
    if (v - v.round()).abs() < 0.005 {
        format!("{:.0}", v)
    } else if (v * 10.0 - (v * 10.0).round()).abs() < 0.005 {
        format!("{:.1}", v)
    } else {
        format!("{:.2}", v)
    }
}

pub(in crate::settings_window) fn parse_float_field(raw: &str) -> Option<f32> {
    let cleaned = raw
        .trim()
        .trim_end_matches('%')
        .trim()
        .trim_end_matches("px")
        .trim()
        .trim_end_matches("PX")
        .trim()
        .trim_end_matches('°')
        .trim()
        .trim_end_matches("ms")
        .trim()
        .replace(',', ".");
    cleaned
        .parse::<f32>()
        .ok()
        .filter(|v| v.is_finite())
}

/// The text a Floating Lyrics field should show for the settings in force.
/// Definition hard upper bound for a floating-lyrics numeric key, if any.
/// Used by the slider so dragging can never leave the defined range even
/// though an unbounded key's soft slider scale may expand with its value.
pub(in crate::settings_window) fn floating_hard_max(key: &str) -> Option<f32> {
    match key {
        "opPlayed" | "opUnplayed" | "opShadow" | "opBgActive" | "opBgIdle"
        | "barTrackOp" | "volTrackOp" | "heavyUiOp" | "heavyVisualOp" | "heavyOverlayOp" | "heavyBgOp" | "heavyMonetOverlay" | "heavyNomandOverlayOp" | "heavyLatentOverlayOp" | "flowSat" | "flowLight" => Some(100.0),
        "flowHue" | "flowPos" => Some(360.0),
        "lines" => Some(6.0),
        "fps" | "heavyFps" => Some(60.0),
        _ => {
            let rest = key
                .strip_prefix("p:")
                .or_else(|| key.strip_prefix("v:"))
                .or_else(|| key.strip_prefix("r:"))?;
            let def = crate::floating_params::bar_param_def(rest)
                .or_else(|| crate::floating_params::rhythm_param_def(rest))?;
            crate::floating_params::param_is_hard_bounded(def).then_some(def.max)
        }
    }
}

pub(in crate::settings_window) fn floating_value_for(f: &FloatingSettings, key: &str) -> String {
    if let Some(rest) = key.strip_prefix("hv:") {
        if let Some((mode, param)) = rest.split_once(':') {
            return fmt_num(hv_get(&f.heavy_stage_params, mode, param));
        }
    }
    if let Some(i) = FL_SLOT_X.iter().position(|k| *k == key) {
        let off = f.slot_offsets.get(i).copied().unwrap_or_default();
        return fmt_num(off.x);
    }
    if let Some(i) = FL_SLOT_Y.iter().position(|k| *k == key) {
        let off = f.slot_offsets.get(i).copied().unwrap_or_default();
        return fmt_num(off.y);
    }
    if let Some(rest) = key.strip_prefix("p:").or_else(|| key.strip_prefix("v:")) {
        let map = if key.starts_with("v:") { &f.vol_params } else { &f.bar_params };
        return fmt_num(crate::floating_params::pval(map, rest));
    }
    if let Some(rest) = key.strip_prefix("r:") {
        return fmt_num(crate::floating_params::pval(&f.rhythm_params, rest));
    }
    if let Some(rest) = key.strip_prefix("pcol:").or_else(|| key.strip_prefix("vcol:")) {
        let map = if key.starts_with("vcol:") { &f.vol_colors } else { &f.bar_colors };
        return map.get(rest).cloned().unwrap_or_default();
    }
    match key {
        "played" => f.played_color.clone(),
        "unplayed" => f.unplayed_color.clone(),
        "shadow" => f.shadow_color.clone(),
        "stroke" => f.stroke_color.clone(),
        "border" => f.border_color.clone(),
        "bgInteractive" => f.bg_interactive.clone(),
        "bgIdle" => f.bg_idle.clone(),
        "barCustom" => f.bar_custom_color.clone(),
        "barScript" => f.bar_color_script.clone(),
        "rhythmCustom" => f.rhythm_custom_color.clone(),
        "rhythmScript" => f.rhythm_color_script.clone(),
        "heavyScale" => fmt_num(f.heavy_stage_scale),
        "heavyMotion" => fmt_num(f.heavy_stage_motion),
        "heavyIntensity" => fmt_num(f.heavy_stage_intensity),
        "heavyFont" => f.heavy_stage_font.clone(),
        "heavyUiOp" => fmt_num(f.heavy_stage_ui_opacity * 100.0),
        "heavySubtitleScale" => fmt_num(f.heavy_stage_subtitle_scale),
        "heavyVisualOp" => fmt_num(f.heavy_stage_visual_opacity * 100.0),
        "heavyOverlayOp" => fmt_num(f.heavy_stage_overlay_opacity * 100.0),
        "heavyBgOp" => fmt_num(f.heavy_stage_bg_opacity * 100.0),
        "heavyMonetBlur" => fmt_num(f.heavy_stage_monet_blur),
        "heavyMonetOverlay" => fmt_num(f.heavy_stage_monet_overlay * 100.0),
        "heavyNomandOverlayOp" => fmt_num(f.heavy_stage_nomand_overlay_opacity * 100.0),
        "heavyLatentOverlayOp" => fmt_num(f.heavy_stage_latent_overlay_opacity * 100.0),
        "hcFocus" => fmt_num(f.heavy_claddagh_focus_scale),
        "hcRadius" => fmt_num(f.heavy_claddagh_radius_scale),
        "hcTilt" => fmt_num(f.heavy_claddagh_ellipse_tilt),
        "hcSpacing" => fmt_num(f.heavy_claddagh_spacing),
        "hcPosX" => fmt_num(f.heavy_claddagh_pos_x),
        "hcPosY" => fmt_num(f.heavy_claddagh_pos_y),
        "hcTrScale" => fmt_num(f.heavy_claddagh_translation_scale),
        "hcTrSpacing" => fmt_num(f.heavy_claddagh_translation_spacing),
        "hClassicFloat" => fmt_num(f.heavy_classic_breath_float),
        "hClassicSpacing" => fmt_num(f.heavy_classic_word_spacing),
        "cadFont" => fmt_num(f.heavy_cadenza_font_scale),
        "cadWidth" => fmt_num(f.heavy_cadenza_width_ratio),
        "cadMotion" => fmt_num(f.heavy_cadenza_motion),
        "cadGlow" => fmt_num(f.heavy_cadenza_glow),
        "cadBeam" => fmt_num(f.heavy_cadenza_beam),
        "partMin" => fmt_num(f.heavy_partita_stagger_min),
        "partMax" => fmt_num(f.heavy_partita_stagger_max),
        "fumeBgObj" => fmt_num(f.heavy_fume_bg_object_opacity),
        "fumeHold" => fmt_num(f.heavy_fume_text_hold),
        "fumeSpeed" => fmt_num(f.heavy_fume_camera_speed),
        "fumeGlow" => fmt_num(f.heavy_fume_glow),
        "fumeHero" => fmt_num(f.heavy_fume_hero_scale),
        "tiltSplit" => fmt_num(f.heavy_tilt_split),
        "tiltStyle" => fmt_num(f.heavy_tilt_style),
        "penArcR" => fmt_num(f.heavy_pendolo_arc_radius),
        "penArcA" => fmt_num(f.heavy_pendolo_arc_angle),
        "penCx" => fmt_num(f.heavy_pendolo_center_x),
        "penCy" => fmt_num(f.heavy_pendolo_center_y),
        "penSnap" => fmt_num(f.heavy_pendolo_tick_snappiness),
        "penActive" => fmt_num(f.heavy_pendolo_active_scale),
        "penTilt" => fmt_num(f.heavy_pendolo_tilt_deg),
        "penTiltAxis" => fmt_num(f.heavy_pendolo_tilt_axis_deg),
        "penParallax" => fmt_num(f.heavy_pendolo_parallax_depth),
        "penHubH" => fmt_num(f.heavy_pendolo_hub_view_height),
        "penHubB" => fmt_num(f.heavy_pendolo_hub_view_back),
        "npUiHide" => fmt_num(f.playback_ui_hide_secs),
        "barThick" => fmt_num(f.bar_thickness),
        "barSpd" => fmt_num(f.bar_speed),
        "barAmt" => fmt_num(f.bar_intensity),
        "barTrack" => f.bar_track_color.clone(),
        "barTrackOp" => fmt_num(f.bar_track_opacity * 100.0),
        "volCustom" => f.volume_custom_color.clone(),
        "volScript" => f.volume_color_script.clone(),
        "volThick" => fmt_num(f.volume_thickness),
        "volSpd" => fmt_num(f.volume_speed),
        "volAmt" => fmt_num(f.volume_intensity),
        "volTrack" => f.volume_track_color.clone(),
        "volTrackOp" => fmt_num(f.volume_track_opacity * 100.0),
        "rhythmH" => fmt_num(f.rhythm_height),
        "rhythmSpd" => fmt_num(f.rhythm_speed),
        "rhythmAmt" => fmt_num(f.rhythm_intensity),
        "rhythmCurve" => fmt_num(f.rhythm_contrast),
        "autoRelock" => f.auto_relock_seconds.to_string(),
        "flowHue" => fmt_num(f.flow_hue),
        "flowSat" => fmt_num(f.flow_sat),
        "flowLight" => fmt_num(f.flow_light),
        "flowHueSpeed" => fmt_num(f.flow_hue_speed),
        "flowSatSpeed" => fmt_num(f.flow_sat_speed),
        "flowLightSpeed" => fmt_num(f.flow_light_speed),
        "flowPos" => fmt_num(f.flow_pos),
        "flowSpread" => fmt_num(f.flow_spread),
        "barGap" => fmt_num(f.bar_gap),
        "toolbarGap" => fmt_num(f.toolbar_gap),
        "rhythmGap" => fmt_num(f.rhythm_gap),
        "fitMargin" => fmt_num(f.fit_margin),
        "hoverHide" => f.hover_hide_delay_ms.to_string(),
        "schemeName" => f
            .color_schemes
            .get(f.active_scheme)
            .map(|s| s.name.clone())
            .unwrap_or_default(),
        "lines" => f.lines.to_string(),
        "fontSize" => fmt_num(f.font_size),
        "letter" => fmt_num(f.letter_spacing),
        "lineGap" => fmt_num(f.line_spacing),
        "strokeW" => fmt_num(f.stroke_width),
        "borderW" => fmt_num(f.border_width),
        "radius" => fmt_num(f.corner_radius),
        "padX" => fmt_num(f.padding_x),
        "padY" => fmt_num(f.padding_y),
        "shadowAngle" => fmt_num(f.shadow_angle),
        "shadowDist" => fmt_num(f.shadow_distance),
        "shadowBlur" => fmt_num(f.shadow_blur),
        "shadowSize" => fmt_num(f.shadow_size),
        "opPlayed" => fmt_num(f.played_opacity * 100.0),
        "opUnplayed" => fmt_num(f.unplayed_opacity * 100.0),
        "opShadow" => fmt_num(f.shadow_opacity * 100.0),
        "opBgActive" => fmt_num(f.bg_interactive_opacity * 100.0),
        "opBgIdle" => fmt_num(f.bg_idle_opacity * 100.0),
        "readPrev" => f.read_prev_color.clone(),
        "fps" => f.fps.to_string(),
        "heavyFps" => f.heavy_stage_fps.to_string(),
        "heavyRenderScale" => fmt_num(f.heavy_stage_render_scale * 100.0),
        "heavyAA" => f.heavy_stage_antialias.clone(),
        "cacheMb" => f.component_cache_mb.to_string(),
        "calibration" => f.calibration_ms.to_string(),
        _ => String::new(),
    }
}

/// One shared collapsible header for both top-level floating sections and
/// their inner subsections: same Chevron icon, same hover target, same toggle
/// state, with only title/icon sizing and indentation differing.
pub(in crate::settings_window) fn floating_collapse_header(
    id: &'static str,
    dom_id: SharedString,
    title: String,
    collapsed: bool,
    indent: f32,
    theme: &Theme,
    cx: &mut Context<SettingsWindow>,
) -> AnyElement {
    let sub = indent > 0.0;
    let mut header = h_flex()
        .id(dom_id)
        .w_full()
        .items_center()
        .gap(px(6.))
        .cursor_pointer()
        .child(
            Icon::new(if collapsed {
                IconName::ChevronRight
            } else {
                IconName::ChevronDown
            })
            .size(px(if sub { 12.0 } else { 14.0 }))
            .text_color(theme.muted_foreground),
        )
        .child(
            div()
                .text_size(px(if sub { 12.5 } else { 13.0 }))
                .font_semibold()
                .text_color(theme.muted_foreground)
                .child(title),
        );
    if sub {
        header = header.px(px(indent)).mt(px(8.));
    }
    header
        .on_click(cx.listener(move |this, _, _, cx| {
            if !this.floating_collapsed.remove(id) {
                this.floating_collapsed.insert(id);
            }
            cx.notify();
        }))
        .into_any_element()
}

/// A collapsible section on the Floating Lyrics page: clicking the title row
/// folds its card away; collapsed cards keep no vertical gaps.
pub(in crate::settings_window) fn floating_section(
    id: &'static str,
    title: String,
    rows: Vec<AnyElement>,
    collapsed: bool,
    theme: &Theme,
    cx: &mut Context<SettingsWindow>,
) -> AnyElement {
    let header = floating_collapse_header(
        id,
        SharedString::from(format!("fl-sec-{id}")),
        title,
        collapsed,
        0.0,
        theme,
        cx,
    );
    if collapsed {
        v_flex().w_full().child(header).into_any_element()
    } else {
        v_flex()
            .w_full()
            .gap(px(8.))
            .child(header)
            .child(card(rows, theme))
            .into_any_element()
    }
}

/// A section whose heading repeats the in-page tab name: skip the collapsible
/// header and draw the rows straight into a card. Inner subsections keep their
/// own headers and collapse state; no row or control is hidden or moved.
pub(in crate::settings_window) fn floating_plain(
    rows: Vec<AnyElement>,
    theme: &Theme,
) -> AnyElement {
    card(rows, theme)
}

/// An inner subgroup that lives inside a larger top-level section: a small
/// collapsible header (its own collapse id) followed by its rows, drawn in the
/// same card so the top-level section list stays short.
pub(in crate::settings_window) fn floating_subsection(
    id: &'static str,
    title: String,
    rows: Vec<AnyElement>,
    collapsed: bool,
    theme: &Theme,
    cx: &mut Context<SettingsWindow>,
) -> AnyElement {
    let header = floating_collapse_header(
        id,
        SharedString::from(format!("fl-sub-{id}")),
        title,
        collapsed,
        8.0,
        theme,
        cx,
    );
    if collapsed {
        v_flex().w_full().child(header).into_any_element()
    } else {
        v_flex().w_full().gap(px(2.)).child(header).children(rows).into_any_element()
    }
}

impl SettingsWindow {
    /// Commits any field on the Floating Lyrics page (hex colour, scheme name,
    /// or numeric value). Invalid input is put back to the value in force.
    pub(in crate::settings_window) fn commit_floating_value(
        &mut self,
        key: &'static str,
        input: &Entity<InputState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let raw = input.read(cx).value().to_string();
        let app = self.app.clone();
        // Per-style colour overrides: empty (or "auto") clears the override.
        if let Some(rest) = key
            .strip_prefix("pcol:")
            .or_else(|| key.strip_prefix("vcol:"))
        {
            let cleaned = raw.trim();
            let val = if cleaned.is_empty() || cleaned.eq_ignore_ascii_case("auto") {
                String::new()
            } else {
                match normalize_hex_color(cleaned) {
                    Some(h) => h,
                    None => {
                        let current = floating_value_for(&app.read(cx).settings.floating, key);
                        input.update(cx, |state, cx| state.set_value(current, window, cx));
                        return;
                    }
                }
            };
            input.update(cx, |state, cx| state.set_value(val.clone(), window, cx));
            let is_vol = key.starts_with("vcol:");
            let k = rest.to_string();
            let _ = app.update(cx, |view, cx| {
                view.update_floating(cx, |s| {
                    let map = if is_vol { &mut s.vol_colors } else { &mut s.bar_colors };
                    if val.is_empty() {
                        map.remove(&k);
                    } else {
                        map.insert(k.clone(), val.clone());
                    }
                });
            });
            return;
        }
        let is_hex = matches!(
            key,
            "played"
                | "unplayed"
                | "shadow"
                | "stroke"
                | "border"
                | "bgInteractive"
                | "bgIdle"
                | "barCustom"
                | "rhythmCustom"
                | "barTrack"
                | "volCustom"
                | "volTrack"
                | "readPrev"
        );
        if is_hex {
            let current = floating_value_for(&app.read(cx).settings.floating, key);
            let Some(normalized) = normalize_hex_color(&raw) else {
                input.update(cx, |state, cx| state.set_value(current, window, cx));
                return;
            };
            input.update(cx, |state, cx| {
                state.set_value(normalized.clone(), window, cx)
            });
            let _ = app.update(cx, |view, cx| {
                view.update_floating(cx, |s| {
                    match key {
                        "played" => s.played_color = normalized.clone(),
                        "unplayed" => s.unplayed_color = normalized.clone(),
                        "shadow" => s.shadow_color = normalized.clone(),
                        "stroke" => s.stroke_color = normalized.clone(),
                        "border" => s.border_color = normalized.clone(),
                        "bgInteractive" => s.bg_interactive = normalized.clone(),
                        "barCustom" => s.bar_custom_color = normalized.clone(),
                        "barTrack" => s.bar_track_color = normalized.clone(),
                        "volCustom" => s.volume_custom_color = normalized.clone(),
                        "volTrack" => s.volume_track_color = normalized.clone(),
                        "rhythmCustom" => s.rhythm_custom_color = normalized.clone(),
                        "readPrev" => s.read_prev_color = normalized.clone(),
                        _ => s.bg_idle = normalized.clone(),
                    }
                    s.sync_active_scheme();
                });
            });
            return;
        }
        if matches!(key, "barScript" | "volScript" | "rhythmScript" | "heavyFont") {
            let cleaned: String = raw.trim().chars().take(240).collect();
            input.update(cx, |state, cx| state.set_value(cleaned.clone(), window, cx));
            let _ = app.update(cx, |view, cx| {
                view.update_floating(cx, |s| match key {
                    "barScript" => s.bar_color_script = cleaned.clone(),
                    "volScript" => s.volume_color_script = cleaned.clone(),
                    "rhythmScript" => s.rhythm_color_script = cleaned.clone(),
                    _ => s.heavy_stage_font = cleaned.clone(),
                });
            });
            return;
        }
        // Per-style numeric parameters: `p:` progress, `v:` volume, `r:` rhythm.
        if let Some(rest) = key
            .strip_prefix("p:")
            .or_else(|| key.strip_prefix("v:"))
            .or_else(|| key.strip_prefix("r:"))
        {
            if let Some(v) = parse_float_field(&raw) {
                if let Some(clamped) = crate::floating_params::clamp_param(rest, v) {
                    let k = rest.to_string();
                    let is_vol = key.starts_with("v:");
                    let is_r = key.starts_with("r:");
                    let _ = app.update(cx, |view, cx| {
                        view.update_floating(cx, |s| {
                            if is_r {
                                s.rhythm_params.insert(k.clone(), clamped);
                            } else if is_vol {
                                s.vol_params.insert(k.clone(), clamped);
                            } else {
                                s.bar_params.insert(k.clone(), clamped);
                            }
                        });
                    });
                }
            }
            let shown = floating_value_for(&app.read(cx).settings.floating, key);
            input.update(cx, |state, cx| state.set_value(shown, window, cx));
            cx.notify();
            return;
        }
        if key == "schemeName" {
            let current = floating_value_for(&app.read(cx).settings.floating, key);
            let mut name: String = raw.trim().chars().take(24).collect();
            if name.is_empty() {
                name = current;
            }
            input.update(cx, |state, cx| state.set_value(name.clone(), window, cx));
            let _ = app.update(cx, |view, cx| {
                view.update_floating(cx, |s| {
                    let idx = s.active_scheme.min(s.color_schemes.len().saturating_sub(1));
                    if let Some(scheme) = s.color_schemes.get_mut(idx) {
                        scheme.name = name.clone();
                    }
                });
            });
            return;
        }
        if let Some(i) = FL_SLOT_X.iter().position(|k| *k == key) {
            if let Some(v) = parse_float_field(&raw) {
                let _ = app.update(cx, |view, cx| {
                    view.update_floating(cx, |s| {
                        s.ensure_offsets(6);
                        s.slot_offsets[i].x = v;
                    });
                });
            }
            let shown = floating_value_for(&app.read(cx).settings.floating, key);
            input.update(cx, |state, cx| state.set_value(shown, window, cx));
            return;
        }
        if let Some(i) = FL_SLOT_Y.iter().position(|k| *k == key) {
            if let Some(v) = parse_float_field(&raw) {
                let _ = app.update(cx, |view, cx| {
                    view.update_floating(cx, |s| {
                        s.ensure_offsets(6);
                        s.slot_offsets[i].y = v;
                    });
                });
            }
            let shown = floating_value_for(&app.read(cx).settings.floating, key);
            input.update(cx, |state, cx| state.set_value(shown, window, cx));
            return;
        }
        if key == "calibration" {
            let cleaned = raw
                .trim()
                .trim_end_matches("ms")
                .trim()
                .trim_end_matches("MS")
                .trim()
                .replace('+', "");
            if let Ok(v) = cleaned.parse::<i64>() {
                let _ = app.update(cx, |view, cx| {
                    view.update_floating(cx, |s| s.calibration_ms = v);
                });
            }
            let shown = floating_value_for(&app.read(cx).settings.floating, key);
            input.update(cx, |state, cx| state.set_value(shown, window, cx));
            return;
        }
        if key == "autoRelock" {
            if let Some(v) = parse_float_field(&raw) {
                let secs = v.max(0.0).round().min(u32::MAX as f32) as u32;
                let _ = app.update(cx, |view, cx| {
                    view.update_floating(cx, |s| s.auto_relock_seconds = secs);
                });
            }
            let shown = floating_value_for(&app.read(cx).settings.floating, key);
            input.update(cx, |state, cx| state.set_value(shown, window, cx));
            return;
        }
        if let Some(rest) = key.strip_prefix("hv:") {
            if let Some((mode, param)) = rest.split_once(':') {
                let def = if mode == "_common" {
                    hv_common_defs().into_iter().find(|d| d.key == param)
                } else if let Some(bg) = mode.strip_prefix("bg:") {
                    hv_bg_defs(bg).into_iter().find(|d| d.key == param)
                } else {
                    hv_mode_defs(mode).into_iter().find(|d| d.key == param)
                };
                if let (Some(v), Some(def)) = (parse_float_field(&raw), def) {
                    let mut v = v.clamp(def.min, def.max);
                    if !def.options.is_empty() {
                        v = v.round().clamp(0.0, def.max);
                    }
                    let full = format!("{mode}:{param}");
                    let _ = app.update(cx, |view, cx| {
                        view.update_floating(cx, |s| {
                            s.heavy_stage_params.insert(full.clone(), v);
                        });
                    });
                }
                let shown = floating_value_for(&app.read(cx).settings.floating, key);
                input.update(cx, |state, cx| state.set_value(shown, window, cx));
                cx.notify();
                return;
            }
        }
        let Some(v) = parse_float_field(&raw) else {
            let shown = floating_value_for(&app.read(cx).settings.floating, key);
            input.update(cx, |state, cx| state.set_value(shown, window, cx));
            return;
        };
        let _ = app.update(cx, |view, cx| {
            view.update_floating(cx, |s| match key {
                "lines" => s.lines = v.round().clamp(1.0, 6.0) as u32,
                "fontSize" => s.font_size = v.max(6.0),
                "letter" => s.letter_spacing = v,
                "lineGap" => s.line_spacing = v,
                "strokeW" => s.stroke_width = v.max(0.0),
                "borderW" => s.border_width = v.max(0.0),
                "radius" => s.corner_radius = v.max(0.0),
                "padX" => s.padding_x = v.max(0.0),
                "padY" => s.padding_y = v.max(0.0),
                "shadowAngle" => s.shadow_angle = v.rem_euclid(360.0),
                "shadowDist" => s.shadow_distance = v.max(0.0),
                "shadowBlur" => s.shadow_blur = v.max(0.0),
                "shadowSize" => s.shadow_size = v.max(0.05),
                "opPlayed" => s.played_opacity = (v / 100.0).clamp(0.0, 1.0),
                "opUnplayed" => s.unplayed_opacity = (v / 100.0).clamp(0.0, 1.0),
                "opShadow" => s.shadow_opacity = (v / 100.0).clamp(0.0, 1.0),
                "opBgActive" => s.bg_interactive_opacity = (v / 100.0).clamp(0.0, 1.0),
                "opBgIdle" => s.bg_idle_opacity = (v / 100.0).clamp(0.0, 1.0),
                "fitMargin" => s.fit_margin = v.max(0.0),
                "hoverHide" => s.hover_hide_delay_ms = v.round().max(0.0).min(u32::MAX as f32 / 2.0) as u32,
                "fps" => s.fps = v.round().clamp(15.0, 60.0) as u32,
                "heavyFps" => s.heavy_stage_fps = v.round().clamp(10.0, 60.0) as u32,
                "heavyRenderScale" => s.heavy_stage_render_scale = (v / 100.0).clamp(0.5, 2.0),
                "barThick" => s.bar_thickness = v.max(1.0),
                "barSpd" => s.bar_speed = v.max(0.0),
                "barAmt" => s.bar_intensity = v.max(0.0),
                "barTrackOp" => s.bar_track_opacity = (v / 100.0).clamp(0.0, 1.0),
                "volThick" => s.volume_thickness = v.max(1.0),
                "volSpd" => s.volume_speed = v.max(0.0),
                "volAmt" => s.volume_intensity = v.max(0.0),
                "volTrackOp" => s.volume_track_opacity = (v / 100.0).clamp(0.0, 1.0),
                "rhythmH" => s.rhythm_height = v.max(4.0),
                "rhythmSpd" => s.rhythm_speed = v.max(0.0),
                "rhythmAmt" => s.rhythm_intensity = v.max(0.0),
                "rhythmCurve" => s.rhythm_contrast = v.max(0.05),
                "flowHue" => s.flow_hue = v.rem_euclid(360.0),
                "flowSat" => s.flow_sat = v.clamp(0.0, 100.0),
                "flowLight" => s.flow_light = v.clamp(0.0, 100.0),
                // Drift speeds and hue-turn spread are user-defined with no
                // upper cap; only their lower bound is enforced.
                "flowHueSpeed" => s.flow_hue_speed = v.max(0.0),
                "flowSatSpeed" => s.flow_sat_speed = v.max(0.0),
                "flowLightSpeed" => s.flow_light_speed = v.max(0.0),
                "flowPos" => s.flow_pos = v.rem_euclid(360.0),
                "flowSpread" => s.flow_spread = v.max(0.0),
                "barGap" => s.bar_gap = v.max(0.0),
                "toolbarGap" => s.toolbar_gap = v.max(0.0),
                "rhythmGap" => s.rhythm_gap = v.max(0.0),
                "heavyScale" => s.heavy_stage_scale = v.clamp(0.6, 1.8),
                "heavyMotion" => s.heavy_stage_motion = v.clamp(0.2, 2.0),
                "heavyIntensity" => s.heavy_stage_intensity = v.clamp(0.2, 2.0),
                "heavyUiOp" => s.heavy_stage_ui_opacity = (v / 100.0).clamp(0.2, 1.0),
                "heavySubtitleScale" => s.heavy_stage_subtitle_scale = v.clamp(0.5, 2.0),
                "heavyVisualOp" => s.heavy_stage_visual_opacity = (v / 100.0).clamp(0.1, 1.0),
                "heavyOverlayOp" => s.heavy_stage_overlay_opacity = (v / 100.0).clamp(0.1, 1.0),
                "heavyBgOp" => s.heavy_stage_bg_opacity = (v / 100.0).clamp(0.0, 1.0),
                "heavyMonetBlur" => s.heavy_stage_monet_blur = v.clamp(0.0, 60.0),
                "heavyMonetOverlay" => s.heavy_stage_monet_overlay = (v / 100.0).clamp(0.0, 1.0),
                "heavyNomandOverlayOp" => s.heavy_stage_nomand_overlay_opacity = (v / 100.0).clamp(0.0, 1.0),
                "heavyLatentOverlayOp" => s.heavy_stage_latent_overlay_opacity = (v / 100.0).clamp(0.0, 1.0),
                "hcFocus" => s.heavy_claddagh_focus_scale = v.clamp(0.0, 1.5),
                "hcRadius" => s.heavy_claddagh_radius_scale = v.clamp(0.5, 1.5),
                "hcTilt" => s.heavy_claddagh_ellipse_tilt = v.clamp(0.0, 60.0),
                "hcSpacing" => s.heavy_claddagh_spacing = v.clamp(-5.0, 20.0),
                "hcPosX" => s.heavy_claddagh_pos_x = v.clamp(-40.0, 40.0),
                "hcPosY" => s.heavy_claddagh_pos_y = v.clamp(-40.0, 40.0),
                "hcTrScale" => s.heavy_claddagh_translation_scale = v.clamp(0.5, 2.0),
                "hcTrSpacing" => s.heavy_claddagh_translation_spacing = v.clamp(-5.0, 20.0),
                "hClassicFloat" => s.heavy_classic_breath_float = v.clamp(0.0, 2.0),
                "hClassicSpacing" => s.heavy_classic_word_spacing = v.clamp(0.0, 2.0),
                "cadFont" => s.heavy_cadenza_font_scale = v.clamp(0.4, 3.0),
                "cadWidth" => s.heavy_cadenza_width_ratio = v.clamp(0.2, 1.0),
                "cadMotion" => s.heavy_cadenza_motion = v.clamp(0.0, 2.0),
                "cadGlow" => s.heavy_cadenza_glow = v.clamp(0.0, 2.0),
                "cadBeam" => s.heavy_cadenza_beam = v.clamp(0.0, 2.0),
                "partMin" => s.heavy_partita_stagger_min = v.clamp(0.0, 200.0),
                "partMax" => s.heavy_partita_stagger_max = v.clamp(0.0, 300.0),
                "fumeBgObj" => s.heavy_fume_bg_object_opacity = v.clamp(0.0, 1.0),
                "fumeHold" => s.heavy_fume_text_hold = v.clamp(0.0, 2.0),
                "fumeSpeed" => s.heavy_fume_camera_speed = v.clamp(0.0, 3.0),
                "fumeGlow" => s.heavy_fume_glow = v.clamp(0.0, 2.0),
                "fumeHero" => s.heavy_fume_hero_scale = v.clamp(0.3, 2.0),
                "tiltSplit" => s.heavy_tilt_split = v.clamp(0.0, 1.0),
                "tiltStyle" => s.heavy_tilt_style = v.clamp(0.0, 1.0),
                "penArcR" => s.heavy_pendolo_arc_radius = v.clamp(0.1, 1.0),
                "penArcA" => s.heavy_pendolo_arc_angle = v.clamp(20.0, 180.0),
                "penCx" => s.heavy_pendolo_center_x = v.clamp(-1.0, 1.0),
                "penCy" => s.heavy_pendolo_center_y = v.clamp(0.0, 1.0),
                "penSnap" => s.heavy_pendolo_tick_snappiness = v.clamp(0.2, 6.0),
                "penActive" => s.heavy_pendolo_active_scale = v.clamp(0.5, 2.0),
                "penTilt" => s.heavy_pendolo_tilt_deg = v.clamp(-60.0, 60.0),
                "penTiltAxis" => s.heavy_pendolo_tilt_axis_deg = v.clamp(-180.0, 180.0),
                "penParallax" => s.heavy_pendolo_parallax_depth = v.clamp(0.0, 3.0),
                "penHubH" => s.heavy_pendolo_hub_view_height = v.clamp(0.2, 4.0),
                "penHubB" => s.heavy_pendolo_hub_view_back = v.clamp(0.0, 4.0),
            "npUiHide" => s.playback_ui_hide_secs = if v.is_finite() { v.clamp(0.0, 30.0) } else { 2.6 },
                "cacheMb" => s.component_cache_mb = v.round().clamp(16.0, 16384.0) as u64,
                _ => {}
            });
        });
        let shown = floating_value_for(&app.read(cx).settings.floating, key);
        input.update(cx, |state, cx| state.set_value(shown, window, cx));
        if matches!(key, "fps" | "heavyFps" | "heavyRenderScale") {
            self.fl_custom_open = None;
        }
        cx.notify();
    }
    /// Activates one of the six colour schemes and refreshes every field so
    /// the page shows the colours and name now in force.
    pub(in crate::settings_window) fn apply_floating_scheme(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let app = self.app.clone();
        let _ = app.update(cx, |view, cx| {
            view.update_floating(cx, |s| {
                s.apply_scheme(index);
            });
        });
        self.refresh_floating_inputs(window, cx);
    }
    /// Applies one swatch (a colour from the 6 schemes, or black/white) to
    /// the live colour field `key` of the active scheme.
    pub(in crate::settings_window) fn apply_floating_color(
        &mut self,
        key: &'static str,
        hex: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let app = self.app.clone();
        let _ = app.update(cx, |view, cx| {
            view.update_floating(cx, |s| {
                if let Some(rest) = key.strip_prefix("pcol:") {
                    s.bar_colors.insert(rest.to_string(), hex.clone());
                } else if let Some(rest) = key.strip_prefix("vcol:") {
                    s.vol_colors.insert(rest.to_string(), hex.clone());
                } else if let Some(rest) = key.strip_prefix("rcol:") {
                    s.rhythm_colors.insert(rest.to_string(), hex.clone());
                } else {
                match key {
                    "played" => s.played_color = hex.clone(),
                    "unplayed" => s.unplayed_color = hex.clone(),
                    "shadow" => s.shadow_color = hex.clone(),
                    "stroke" => s.stroke_color = hex.clone(),
                    "border" => s.border_color = hex.clone(),
                    "bgInteractive" => s.bg_interactive = hex.clone(),
                    "bgIdle" => s.bg_idle = hex.clone(),
                    "barCustom" => s.bar_custom_color = hex.clone(),
                    "barTrack" => s.bar_track_color = hex.clone(),
                    "volCustom" => s.volume_custom_color = hex.clone(),
                    "volTrack" => s.volume_track_color = hex.clone(),
                    "rhythmCustom" => s.rhythm_custom_color = hex.clone(),
                    "readPrev" => s.read_prev_color = hex.clone(),
                    _ => {}
                }
                }
                s.sync_active_scheme();
            });
        });
        self.refresh_floating_inputs(window, cx);
        cx.notify();
    }
    pub(in crate::settings_window) fn refresh_floating_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // 只借读设置并算出每个输入框应有的文本，避免每次点击都把整份
        // FloatingSettings（配色方案、参数表、字符串）完整 clone 一遍。
        let values: Vec<(&'static str, String)> = {
            let app = self.app.read(cx);
            let f = &app.settings.floating;
            self.floating_inputs
                .keys()
                .map(|key| (*key, floating_value_for(f, key)))
                .collect()
        };
        for (key, value) in values {
            let Some(input) = self.floating_inputs.get(key) else {
                continue;
            };
            // 只写真正变化的输入框：按钮/开关刷新时不再把几十个未变的
            // InputState 全部重新 set_value 触发订阅与重绘。
            if input.read(cx).value().as_ref() != value.as_str() {
                input.update(cx, |state, cx| state.set_value(value, window, cx));
            }
        }
    }
    /// A compact settings button that edits FloatingSettings through the same
    /// AppView path as the overlay itself.
    pub(in crate::settings_window) fn floating_action(
        &self,
        id: impl Into<SharedString>,
        label: String,
        selected: bool,
        edit: impl Fn(&mut FloatingSettings) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let app = self.app.clone();
        Button::new(id.into())
            .label(label)
            .compact()
            .when(selected, |b| b.primary())
            .when(!selected, |b| b.ghost())
            .on_click(cx.listener(move |this, _, window, cx| {
                let _ = app.update(cx, |view, cx| {
                    view.update_floating(cx, |s| edit(s));
                });
                // Keep every numeric field in step with button-driven edits
                // (calibration ±0.5 s, steppers, alignment, toggles, …).
                this.refresh_floating_inputs(window, cx);
            }))
            .into_any_element()
    }
    /// Writes one numeric floating-lyric value by key (style params + shared
/// sliders) and keeps the matching text input in sync.
    pub(in crate::settings_window) fn fl_set_param(&mut self, key: &'static str, raw: f32, window: &mut Window, cx: &mut Context<Self>) {
        if !raw.is_finite() {
            return;
        }
        let app = self.app.clone();
        // Write the canonical sanitized value back, not the raw drag/typed
        // number: hard-bounded fields (opacities 0–100%, cyclic hue 0–360,
        // counts, etc.) must visibly snap to their real limit.
        let _ = app.update(cx, |view, cx| {
            if let Some(rest) = key.strip_prefix("p:").or_else(|| key.strip_prefix("v:")).or_else(|| key.strip_prefix("r:")) {
                if let Some(v) = crate::floating_params::clamp_param(rest, raw) {
                    let k = rest.to_string();
                    let is_vol = key.starts_with("v:");
                    let is_r = key.starts_with("r:");
                    view.update_floating(cx, |s| {
                        if is_r {
                            s.rhythm_params.insert(k.clone(), v);
                        } else if is_vol {
                            s.vol_params.insert(k.clone(), v);
                        } else {
                            s.bar_params.insert(k.clone(), v);
                        }
                    });
                }
                return;
            }
            let v = raw.clamp(-1.0e9, 1.0e9);
            view.update_floating(cx, |s| match key {
                "barThick" => s.bar_thickness = v.max(1.0),
                "barSpd" => s.bar_speed = v.max(0.0),
                "barAmt" => s.bar_intensity = v.max(0.0),
                "volThick" => s.volume_thickness = v.max(1.0),
                "volSpd" => s.volume_speed = v.max(0.0),
                "volAmt" => s.volume_intensity = v.max(0.0),
                "barTrackOp" => s.bar_track_opacity = (v / 100.0).clamp(0.0, 1.0),
                "volTrackOp" => s.volume_track_opacity = (v / 100.0).clamp(0.0, 1.0),
                "rhythmH" => s.rhythm_height = v.max(4.0),
                "rhythmSpd" => s.rhythm_speed = v.max(0.0),
                "rhythmAmt" => s.rhythm_intensity = v.max(0.0),
                "rhythmCurve" => s.rhythm_contrast = v.max(0.05),
                "barGap" => s.bar_gap = v.max(0.0),
                "toolbarGap" => s.toolbar_gap = v.max(0.0),
                "rhythmGap" => s.rhythm_gap = v.max(0.0),
                "flowHue" => s.flow_hue = v.rem_euclid(360.0),
                "flowSat" => s.flow_sat = v.clamp(0.0, 100.0),
                "flowLight" => s.flow_light = v.clamp(0.0, 100.0),
                "flowHueSpeed" => s.flow_hue_speed = v.max(0.0),
                "flowSatSpeed" => s.flow_sat_speed = v.max(0.0),
                "flowLightSpeed" => s.flow_light_speed = v.max(0.0),
                "flowPos" => s.flow_pos = v.rem_euclid(360.0),
                "flowSpread" => s.flow_spread = v.max(0.0),
                "fontSize" => s.font_size = v.max(6.0),
                "letter" => s.letter_spacing = v,
                "lineGap" => s.line_spacing = v,
                "strokeW" => s.stroke_width = v.max(0.0),
                "borderW" => s.border_width = v.max(0.0),
                "radius" => s.corner_radius = v.max(0.0),
                "padX" => s.padding_x = v.max(0.0),
                "padY" => s.padding_y = v.max(0.0),
                "shadowAngle" => s.shadow_angle = v.rem_euclid(360.0),
                "shadowDist" => s.shadow_distance = v.max(0.0),
                "shadowBlur" => s.shadow_blur = v.max(0.0),
                "shadowSize" => s.shadow_size = v.max(0.05),
                "opPlayed" => s.played_opacity = (v / 100.0).clamp(0.0, 1.0),
                "opUnplayed" => s.unplayed_opacity = (v / 100.0).clamp(0.0, 1.0),
                "opShadow" => s.shadow_opacity = (v / 100.0).clamp(0.0, 1.0),
                "opBgActive" => s.bg_interactive_opacity = (v / 100.0).clamp(0.0, 1.0),
                "opBgIdle" => s.bg_idle_opacity = (v / 100.0).clamp(0.0, 1.0),
                "hoverHide" => s.hover_hide_delay_ms = v.max(0.0).round() as u32,
                "fitMargin" => s.fit_margin = v.max(0.0),
                _ => {}
            });
        });
        let shown = floating_value_for(&app.read(cx).settings.floating, key);
        if let Some(input) = self.floating_inputs.get(key) {
            input.update(cx, |state, cx| state.set_value(shown, window, cx));
        }
        cx.notify();
    }
    pub(in crate::settings_window) fn finish_fl_slider_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(key) = self.fl_dragging_slider.take() {
            let v = self.fl_dragging_value;
            self.fl_set_param(key, v, window, cx);
            cx.notify();
        }
    }
    /// A compact track slider (drag or click to position) meant to sit directly
    /// in parallel with the exact-value input. Dragging only moves the visual
    /// thumb/fill; the value is committed once, on mouse release, so dragging
    /// never stutters from live settings writes.
    pub(in crate::settings_window) fn fl_slider(
        &self,
        key: &'static str,
        value: f32,
        min: f32,
        soft_max: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let live_value = if self.fl_dragging_slider == Some(key) {
            self.fl_dragging_value
        } else {
            value
        };
        let hard_max = floating_hard_max(key);
        let hi = match hard_max {
            Some(h) => h.max(min + 0.001),
            None => soft_max.max(live_value.abs() * 1.35 + 0.01).max(min + 0.001),
        };
        let ratio = ((live_value - min) / (hi - min)).clamp(0.0, 1.0);
        let bounds: std::rc::Rc<std::cell::Cell<Option<Bounds<Pixels>>>> =
            std::rc::Rc::new(std::cell::Cell::new(None));
        let b1 = bounds.clone();
        let bd = bounds.clone();
        const TRACK_W: f32 = 112.0;
        const THUMB: f32 = 10.0;
        let fill_w = (TRACK_W * ratio).max(1.0);
        let thumb_left = (TRACK_W * ratio - THUMB * 0.5).clamp(0.0, TRACK_W - THUMB);
        div()
            .id(SharedString::from(format!("fl-slider-{key}")))
            .relative()
            .w(px(TRACK_W))
            .h(px(18.0))
            .flex_shrink_0()
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _window, cx| {
                    cx.stop_propagation();
                    if let Some(area) = bd.get() {
                        let x0 = f32::from(area.origin.x);
                        let w = f32::from(area.size.width).max(1.0);
                        let r = ((f32::from(event.position.x) - x0) / w).clamp(0.0, 1.0);
                        this.fl_dragging_slider = Some(key);
                        this.fl_dragging_value = min + r * (hi - min);
                        this.fl_dragging_x0 = x0;
                        this.fl_dragging_w = w;
                        this.fl_dragging_min = min;
                        this.fl_dragging_hi = hi;
                        cx.notify();
                    }
                }),
            )
            // No `on_mouse_move` / `on_mouse_up_out` here: pointer movement is
            // followed by the page-root handler and the drag only ends on mouse
            // release, even if the pointer leaves the track (or the window).
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, _event: &MouseUpEvent, window, cx| {
                    if this.fl_dragging_slider == Some(key) {
                        cx.stop_propagation();
                        this.finish_fl_slider_drag(window, cx);
                    }
                }),
            )
            .child(
                canvas(move |area, _, _| b1.set(Some(area)), |_, _, _, _| {})
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
            )
            // Full-length visible base track (unfilled part stays readable).
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top(px(7.0))
                    .w(px(TRACK_W))
                    .h(px(4.0))
                    .rounded_full()
                    .bg(rgba(0xFFFFFF52)),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top(px(7.0))
                    .w(px(fill_w))
                    .h(px(4.0))
                    .rounded_full()
                    .bg(rgb(0x7FA6FF)),
            )
            .child(
                div()
                    .absolute()
                    .left(px(thumb_left))
                    .top(px(4.0))
                    .w(px(THUMB))
                    .h(px(THUMB))
                    .rounded_full()
                    .bg(rgb(0xEAF0FF)),
            )
            .into_any_element()
    }
    pub(in crate::settings_window) fn floating_switch(
        &self,
        id: &'static str,
        checked: bool,
        theme: &Theme,
        edit: impl Fn(&mut FloatingSettings, bool) + 'static,
    ) -> AnyElement {
        native_switch(
            SharedString::from(format!("floating-switch-{id}")),
            checked,
            false,
            theme,
            self.app.clone(),
            move |view, next, cx| view.update_floating(cx, |s| edit(s, next)),
        )
    }
    /// The Floating Lyrics settings page. Everything here edits the single
    /// `floatingLyrics` block in Settings through `AppView::update_floating`,
    /// so the overlay and this page never disagree.
    pub(in crate::settings_window) fn floating_page(
        &self,
        kind: PageKind,
        theme: &Theme,
        lang: Language,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let zh = lang == Language::Chinese;
        let t = move |en: &'static str, cn: &'static str| -> String {
            if zh { cn.to_string() } else { en.to_string() }
        };
        let f = self.app.read(cx).settings.floating.clone();

        // One typed numeric field using the project's own Input component.
        let num_input = |key: &'static str, suffix: &'static str, width: f32| -> AnyElement {
            let Some(input) = self.floating_inputs.get(key).cloned() else {
                return div().into_any_element();
            };
            // Fixed width: numeric fields sit next to siblings (three-cell
            // HSL rows, X/Y offsets, stepper buttons), so growing with the
            // digit count would push neighbouring controls sideways. Callers
            // pass the exact width that fits the field's suffix and range.
            let fit = width.max(54.0);
            h_flex()
                .flex_shrink_0()
                .gap(px(4.))
                .items_center()
                .child(flat_input_box(&input, fit, theme))
                .when(!suffix.is_empty(), |d| {
                    d.child(
                        div()
                            .flex_shrink_0()
                            .text_size(px(12.))
                            .text_color(theme.muted_foreground)
                            .child(suffix),
                    )
                })
                .into_any_element()
        };

        // Slider rows use a fixed-width value box: the dynamic fit above made
            // the input grow/shrink with the number of digits and pushed the
            // slider sideways whenever the value changed. Fixed track + fixed
            // value area keeps every slider row completely still.
        let num_input_fixed = |key: &'static str, suffix: &'static str| -> AnyElement {
            let Some(input) = self.floating_inputs.get(key).cloned() else {
                return div().into_any_element();
            };
            h_flex()
                .w(px(112.0))
                .flex_shrink_0()
                .justify_end()
                .gap(px(4.))
                .items_center()
                .child(flat_input_box(&input, 84.0, theme))
                .when(!suffix.is_empty(), |d| {
                    d.child(
                        div()
                            .text_size(px(12.))
                            .text_color(theme.muted_foreground)
                            .child(suffix),
                    )
                })
                .into_any_element()
        };

        // Preset pills followed by one "Custom" pill. Clicking Custom turns
        // that last spot into a focused numeric field (the same interaction as
        // Cover Scale / backdrop clarity); confirming writes the value and the
        // pill returns. Keeps every option on one row inside the 304 px rail.
        let preset_custom = |key: &'static str,
                              presets: &'static [(f32, &'static str)],
                              current: f32,
                              eps: f32,
                              edit: fn(&mut FloatingSettings, f32),
                              custom_label: fn(f32) -> String,
                              unit: &'static str,
                              field_w: f32,
                              cx: &mut Context<Self>|
         -> AnyElement {
            let mut choices: Vec<AnyElement> = Vec::new();
            for &(val, label) in presets {
                let selected = (current - val).abs() < eps && self.fl_custom_open != Some(key);
                let app = self.app.clone();
                choices.push(
                    Button::new(SharedString::from(format!("fl-{key}-{val}")))
                        .label(SharedString::from(label))
                        .when(selected, |b| b.primary())
                        .when(!selected, |b| b.ghost())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.fl_custom_open = None;
                            let _ = app.update(cx, |view, cx| {
                                view.update_floating(cx, |s| edit(s, val));
                            });
                            this.refresh_floating_inputs(window, cx);
                            cx.notify();
                        }))
                        .into_any_element(),
                );
            }
            if self.fl_custom_open == Some(key) {
                if let Some(input) = self.floating_inputs.get(key).cloned() {
                    let mut field = h_flex()
                        .gap(px(4.))
                        .items_center()
                        .child(flat_input_box(&input, field_w, theme));
                    if !unit.is_empty() {
                        field = field.child(
                            div()
                                .text_size(px(12.))
                                .text_color(theme.muted_foreground)
                                .child(unit),
                        );
                    }
                    choices.push(field.into_any_element());
                }
            } else {
                let is_preset = presets.iter().any(|(v, _)| (current - *v).abs() < eps);
                let label = if is_preset {
                    t("Custom", "自定义").to_string()
                } else {
                    custom_label(current)
                };
                let input = self.floating_inputs.get(key).cloned();
                choices.push(
                    Button::new(SharedString::from(format!("fl-{key}-custom")))
                        .label(SharedString::from(label))
                        .when(!is_preset, |b| b.primary())
                        .when(is_preset, |b| b.ghost())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.fl_custom_open = Some(key);
                            if let Some(input) = &input {
                                let shown = floating_value_for(
                                    &this.app.read(cx).settings.floating,
                                    key,
                                );
                                input.update(cx, |state, cx| {
                                    state.set_value(shown, window, cx);
                                    state.focus(window, cx);
                                });
                            }
                            cx.notify();
                        }))
                        .into_any_element(),
                );
            }
            h_flex()
                .gap(px(5.))
                .items_center()
                .children(choices)
                .into_any_element()
        };

        // Standard numeric control: full-length slider + exact-value box side
        // by side, right-aligned in the fixed control rail. Every numeric row
        // uses the same 112 px track and the same 8 px gap, so rails line up.
        let slider_num = |key: &'static str,
                          value: f32,
                          min: f32,
                          soft: f32,
                          unit: &'static str,
                          cx: &mut Context<Self>|
         -> AnyElement {
            h_flex()
                .w_full()
                .justify_end()
                .gap(px(8.))
                .items_center()
                .child(self.fl_slider(key, value, min, soft, cx))
                .child(num_input_fixed(key, unit))
                .into_any_element()
        };

        // ---- Display ----
        let mut display_rows: Vec<AnyElement> = Vec::new();
        // 校准与对齐：逐槽偏移 + 歌词校准，悬浮歌词页内独立 Tab.
        let mut align_rows: Vec<AnyElement> = Vec::new();
        // 窗口、工具条、锁定与置顶类设置集中成一个分组，避免与歌词排版/逐字
        // 行为交错混排；分组仍留在“显示与行为”卡片内，不增加顶层大类。
        let mut window_rows: Vec<AnyElement> = Vec::new();
        display_rows.push(row(
            &t("Enable Floating Lyrics", "启用悬浮歌词"),
            &t(
                "Off destroys the overlay window and its timer completely; nothing runs in the background.",
                "关闭后立即销毁悬浮窗和计时器，完全不在后台运行、不占性能。",
            ),
            self.floating_switch("enabled", f.enabled, theme, |s, next| s.enabled = next),
            theme,
        ));
        window_rows.push(row(
            &t("Orientation", "排列方向"),
            &t(
                "Switches the whole window and layout, not just the text direction. The lyric box stays fixed; drag any corner like a normal window to resize freely or use Reset Window below.",
                "整体切换窗口与布局，不只是文字方向；歌词框保持固定，可拖四角像普通窗口一样自由缩放，也可用下方“重置窗口”。",
            ),
            h_flex()
                .gap(px(6.))
                .child(self.floating_action(
                    "fl-orient-h",
                    t("Horizontal", "横排"),
                    f.orientation == FloatingOrientation::Horizontal,
                    |s| {
                        s.switch_orientation_profile(FloatingOrientation::Horizontal);
                    },
                    cx,
                ))
                .child(self.floating_action(
                    "fl-orient-v",
                    t("Vertical", "竖排"),
                    f.orientation == FloatingOrientation::Vertical,
                    |s| {
                        s.switch_orientation_profile(FloatingOrientation::Vertical);
                    },
                    cx,
                ))
                .into_any_element(),
            theme,
        ));
        if f.orientation == FloatingOrientation::Vertical {
            window_rows.push(row(
                &t("Rotate Symbols 90° (Vertical)", "竖排符号右旋 90°"),
                &t(
                    "Vertical layout only: punctuation and symbols turn 90° clockwise so they read naturally in a column; letters, digits and CJK characters stay upright. Shadows, outline, karaoke fill and spacing still use the original unrotated geometry, so every other effect behaves exactly as before.",
                    "仅竖排生效：标点与符号顺时针旋转 90°，在竖列中更直观；文字、字母和数字保持正向不旋转。阴影角度/距离、描边、逐字填充与字格尺寸仍按未旋转时的原始几何计算，其他功能完全不受影响。",
                ),
                self.floating_switch("rotateSymbols", f.rotate_symbols, theme, |s, next| {
                    s.rotate_symbols = next
                }),
                theme,
            ));
        }
        display_rows.push(row(
            &t("Lyric Overflow (fixed box)", "歌词自适应方式（歌词框固定）"),
            &t(
                "The lyric box never resizes or moves. Shrink: only the row/column that does not fit gets a smaller font size. Scroll: keeps the font size and scrolls that row from its first glyph to its last inside the box over the line's own duration, with an adaptive speed.",
                "歌词框大小和位置始终不变，只让歌词自己适应：缩放字号＝哪一排/列放不下就只缩小哪一排的字号，放得下的不缩；逐排滚动＝保持字号，在当前排自己的时长内从第一个字自适应滚动到最后一个字。",
            ),
            h_flex()
                .gap(px(6.))
                .child(self.floating_action(
                    "fl-fit-shrink",
                    t("Shrink Font Per Row", "逐排缩放字号"),
                    f.lyric_fit_mode == FloatingLyricFit::Shrink,
                    |s| s.lyric_fit_mode = FloatingLyricFit::Shrink,
                    cx,
                ))
                .child(self.floating_action(
                    "fl-fit-scroll",
                    t("Scroll Per Row", "逐排滚动"),
                    f.lyric_fit_mode == FloatingLyricFit::Scroll,
                    |s| s.lyric_fit_mode = FloatingLyricFit::Scroll,
                    cx,
                ))
                .into_any_element(),
            theme,
        ));
        let vertical_now = f.orientation == FloatingOrientation::Vertical;
        window_rows.push(row(
            &t("Toolbar Position", "工具条位置"),
            &t(
                "The toolbar is its own block beside the lyrics. Both bars (progress + volume) sit on the outer side of the toolbar: above/below it in horizontal, left/right of it in vertical. Bars are visible only while the toolbar is visible.",
                "工具条是独立区块，不挡歌词。进度条与音量条一起放在工具条外侧：横排在工具条上/下，竖排在工具条左/右；只在工具条显示时可见、可拖动。",
            ),
            if vertical_now {
                h_flex()
                    .gap(px(6.))
                    .child(self.floating_action(
                        "fl-side-left",
                        t("Left", "左侧"),
                        f.toolbar_side == FloatingToolbarSide::Left,
                        |s| s.toolbar_side = FloatingToolbarSide::Left,
                        cx,
                    ))
                    .child(self.floating_action(
                        "fl-side-right",
                        t("Right", "右侧"),
                        f.toolbar_side == FloatingToolbarSide::Right,
                        |s| s.toolbar_side = FloatingToolbarSide::Right,
                        cx,
                    ))
                    .into_any_element()
            } else {
                h_flex()
                    .gap(px(6.))
                    .child(self.floating_action(
                        "fl-side-top",
                        t("Top", "上方"),
                        f.toolbar_side == FloatingToolbarSide::Top,
                        |s| s.toolbar_side = FloatingToolbarSide::Top,
                        cx,
                    ))
                    .child(self.floating_action(
                        "fl-side-bottom",
                        t("Bottom", "下方"),
                        f.toolbar_side == FloatingToolbarSide::Bottom,
                        |s| s.toolbar_side = FloatingToolbarSide::Bottom,
                        cx,
                    ))
                    .into_any_element()
            },
            theme,
        ));
        window_rows.push(row(
            &t("Toolbar Hide Delay", "工具条隐藏延迟"),
            &t("After the pointer leaves, the toolbar, both bars and the interactive background stay for this many milliseconds before hiding.", "鼠标移出后，工具条、两条滑块与交互态背景继续保留这么多毫秒再一起隐藏。"),
            slider_num("hoverHide", f.hover_hide_delay_ms as f32, 0.0, 3000.0, "ms", cx),
            theme,
        ));
        display_rows.push(row(
            &t("Visible Lines / Columns", "显示行数 / 列数"),
            &t("1–6 lines (horizontal) or columns (vertical). You can also type the number.", "1–6 行（横排）或列（竖排），可直接输入数字。"),
            num_input("lines", "", 84.0),
            theme,
        ));
        display_rows.push(row(
            &t("Karaoke Mode", "逐字模式"),
            &t(
                "Progress Fill: the current glyph fills smoothly like a progress bar as the line plays. Per Character: glyphs light up one by one. Per Line: the whole line lights at once.",
                "进度条：当前字按时间比例平滑填充，像进度条一样推进；逐字：按字依次点亮；逐行：整行一起点亮。",
            ),
            h_flex()
                .gap(px(4.))
                .child(self.floating_action("fl-kar-progress", t("Progress Fill", "进度条"), f.karaoke == FloatingKaraoke::Progress, |s| s.karaoke = FloatingKaraoke::Progress, cx))
                .child(self.floating_action("fl-kar-even", t("Per Character", "逐字"), f.karaoke == FloatingKaraoke::Even, |s| s.karaoke = FloatingKaraoke::Even, cx))
                .child(self.floating_action("fl-kar-line", t("Per Line", "逐行"), f.karaoke == FloatingKaraoke::Line, |s| s.karaoke = FloatingKaraoke::Line, cx))
                .into_any_element(),
            theme,
        ));
        if f.karaoke != FloatingKaraoke::Line {
            display_rows.push(row(
                &t("Karaoke Fallback", "兜底模式"),
                &t(
                    "Used when the lyric file has no per-word timing: spread the line's time evenly across characters, or light the whole line at once.",
                    "当歌词没有逐字时间时使用：均匀分散（按整行时间平分到每个字）或整行高亮。",
                ),
                h_flex()
                    .gap(px(6.))
                    .child(self.floating_action("fl-kar-fb-even", t("Even Spread", "均匀分散"), f.karaoke_fallback == FloatingKaraokeFallback::Even, |s| s.karaoke_fallback = FloatingKaraokeFallback::Even, cx))
                    .child(self.floating_action("fl-kar-fb-line", t("Whole Line", "整行高亮"), f.karaoke_fallback == FloatingKaraokeFallback::Line, |s| s.karaoke_fallback = FloatingKaraokeFallback::Line, cx))
                    .into_any_element(),
                theme,
            ));
        }
        display_rows.push(row(
            &t("Alignment", "对齐"),
            &t("Default alignment for shorter lines inside the content box; the per-slot X/Y offsets below are applied on top of it.", "较短歌词在内容框中的默认对齐；下方各槽位的 X/Y 偏移在此基础上叠加。"),
            h_flex()
                .gap(px(6.))
                .child(self.floating_action("fl-align-start", t("Start", "起始"), f.align == FloatingAlign::Start, |s| s.align = FloatingAlign::Start, cx))
                .child(self.floating_action("fl-align-center", t("Center", "居中"), f.align == FloatingAlign::Center, |s| s.align = FloatingAlign::Center, cx))
                .child(self.floating_action("fl-align-end", t("End", "末尾"), f.align == FloatingAlign::End, |s| s.align = FloatingAlign::End, cx))
                .into_any_element(),
            theme,
        ));
        {
            let mut slot_offset_rows: Vec<AnyElement> = Vec::new();
            let slots = f.lines.clamp(1, 6) as usize;
            for i in 0..slots {
                let label = if zh {
                    format!("第 {} 槽位偏移", i + 1)
                } else {
                    format!("Slot {} Offset", i + 1)
                };
                let control = h_flex()
                    .w_full()
                    .justify_end()
                    .gap(px(6.))
                    .items_center()
                    .child(div().text_size(px(12.)).text_color(theme.muted_foreground).child("X"))
                    .child(num_input(FL_SLOT_X[i], "%", 84.0))
                    .child(div().text_size(px(12.)).text_color(theme.muted_foreground).child("Y"))
                    .child(num_input(FL_SLOT_Y[i], "%", 84.0));
                slot_offset_rows.push(row(
                    &label,
                    &t(
                        "Percent of the rendered glyph size, applied after the global alignment above. X: positive moves left, negative right. Y: positive moves up, negative down. Can exceed 100%; only this slot moves and it scales with auto-fit shrinking.",
                        "按实际渲染字号的百分比计算，在上方全局对齐之后作用。X 正值向左、负值向右；Y 正值向上、负值向下。可超过 100%；只移动本槽，并随自适应缩字等比缩放。",
                    ),
                    control.into_any_element(),
                    theme,
                ));
            }
            align_rows.push(floating_subsection(
                "slotOffset",
                t("Per-slot Offset", "逐槽偏移"),
                slot_offset_rows,
                self.floating_collapsed.contains("slotOffset"),
                theme,
                cx,
            ));
        }
        display_rows.push(row(
            &t("Page Turn After Full Page", "整页翻页（所有可见句唱完再翻）"),
            &t(
                "On: every visible row/column stays in place until ALL lines on the page finish singing, then the whole page is replaced by the next lines (1–2 → 3–4 → 5–6). Off: advance one line at a time.",
                "开启：当前整页（例如第 1、2 句）保持不动，等这一页全部唱完后再整体替换为下一页（第 3、4 句，再到第 5、6 句）。关闭：每唱完一句就逐句上移。",
            ),
            self.floating_switch("pageTurn", f.lyric_page_turn, theme, |s, next| s.lyric_page_turn = next),
            theme,
        ));
        window_rows.push(row(
            &t("Locked (Click-through)", "锁定（鼠标穿透）"),
            &t(
                "Locked ignores the mouse and cannot be dragged or resized. Move the pointer to the exact centre of the toolbar band (the same slot the toolbar uses when visible) and a small square-backed lock icon appears — click it to unlock; move away and it hides. Unlock position and size are fixed.",
                "锁定后整窗鼠标穿透、不能拖动或缩放；鼠标靠近工具条区域的正中心（与工具条显示时同一位置）时才显示一个带静态底色的小锁图标，点击解锁，移开即隐藏。位置与大小固定。",
            ),
            self.floating_switch("locked", f.locked, theme, |s, next| s.locked = next),
            theme,
        ));
        window_rows.push(row(
            &t("Auto Relock", "自动重新锁定"),
            &t("Switch on, then set the idle seconds with the − / + buttons or the centered box. After you unlock and leave it untouched for that long, it locks itself (click-through) again. Switch off disables auto-relock.", "打开开关后，用左右两边的 − / + 或中间输入框设置空闲秒数。解锁后若鼠标离开且 N 秒内没有拖动、缩放或操作工具条，会自动重新锁定为鼠标穿透；关闭开关即不自动锁定。"),
            {
                let app_relock = self.app.clone();
                let relock_input = self.floating_inputs.get("autoRelock").cloned();
                let sw = Switch::new(SharedString::from("floating-switch-relock"))
                    .checked(f.auto_relock_seconds > 0)
                    .color(theme.primary)
                    .on_change(move |next, window, cx| {
                        let on = *next;
                        let val = if on { 60u32 } else { 0u32 };
                        app_relock.update(cx, |view, cx| {
                            view.update_floating(cx, |s| s.auto_relock_seconds = val);
                        });
                        if let Some(inp) = &relock_input {
                            inp.update(cx, |state, cx| {
                                state.set_value(val.to_string(), window, cx);
                            });
                        }
                    });
                let mut ctrl = h_flex().w_full().justify_end().gap(px(8.)).items_center();
                if f.auto_relock_seconds > 0 {
                    ctrl = ctrl.child(
                        h_flex()
                            .gap(px(4.))
                            .items_center()
                            .child(self.floating_action(
                                "fl-relock-minus",
                                "−".to_string(),
                                false,
                                |s| {
                                    s.auto_relock_seconds = if s.auto_relock_seconds <= 5 {
                                        0
                                    } else {
                                        s.auto_relock_seconds - 5
                                    };
                                },
                                cx,
                            ))
                            .child(num_input("autoRelock", "s", 78.0))
                            .child(self.floating_action(
                                "fl-relock-plus",
                                "+".to_string(),
                                false,
                                |s| {
                                    s.auto_relock_seconds = if s.auto_relock_seconds == 0 {
                                        5
                                    } else {
                                        s.auto_relock_seconds.saturating_add(5)
                                    };
                                },
                                cx,
                            )),
                    );
                }
                // The switch itself stays pinned to the right edge of the rail
                // (same edge as every other switch); the stepper appears to its
                // left only while armed, so toggling never shifts the switch.
                ctrl.child(sw).into_any_element()
            },
            theme,
        ));
        window_rows.push(row(
            &t("Always-on-top Level", "置顶级别"),
            &t("Force re-asserts z-order often; Windows secure desktop and UAC cannot be overridden by any app.", "强制最高级会高频重申置顶；Windows 安全桌面和 UAC 界面任何应用都无法覆盖。"),
            h_flex()
                .gap(px(4.))
                .child(self.floating_action("fl-top-normal", t("Normal", "普通"), f.topmost == FloatingTopmost::Normal, |s| s.topmost = FloatingTopmost::Normal, cx))
                .child(self.floating_action("fl-top-windowed", t("Win FS", "无边框全屏"), f.topmost == FloatingTopmost::Windowed, |s| s.topmost = FloatingTopmost::Windowed, cx))
                .child(self.floating_action("fl-top-force", t("Force", "强制最高"), f.topmost == FloatingTopmost::Force, |s| s.topmost = FloatingTopmost::Force, cx))
                .into_any_element(),
            theme,
        ));
        window_rows.push(row(
            &t("Reset Window", "重置窗口"),
            &t("Reset Size makes the window hug the current lyric box again; Reset Position moves it back onto the current screen. Neither changes your saved lyric style.", "重置大小：让窗口重新适配当前歌词框；重置位置：把窗口移回当前屏幕。两者都不会改动你的歌词样式设置。"),
            h_flex()
                .gap(px(4.))
                .items_center()
                .child({
                    let app = self.app.clone();
                    Button::new("fl-reset-size")
                        .label(t("Reset Size", "重置大小"))
                        .ghost()
                        .on_click(cx.listener(move |_, _, _, cx| {
                            let _ = app.update(cx, |view, cx| view.reset_floating_size(cx));
                        }))
                        .into_any_element()
                })
                .child({
                    let app = self.app.clone();
                    Button::new("fl-reset-pos")
                        .label(t("Reset Position", "重置位置"))
                        .ghost()
                        .on_click(cx.listener(move |_, _, _, cx| {
                            let _ = app.update(cx, |view, cx| view.reset_floating_position(cx));
                        }))
                        .into_any_element()
                })
                .into_any_element(),
            theme,
        ));

        // ---- Typography ----
        let mut type_rows: Vec<AnyElement> = Vec::new();
        type_rows.push(row(
            &t("Font Family", "字体"),
            &t("Pick any installed Windows font for the floating lyrics. “System” uses the Windows UI default (Microsoft YaHei UI).", "从系统已装字体中选择悬浮歌词字体；“系统”使用 Windows 界面默认字体 Microsoft YaHei UI。"),
            self.font_family_control("floating", f.font_family.clone(), lang, theme, cx),
            theme,
        ));
        type_rows.push(row(
            &t("Font Size", "字号"),
            &t("Logical pixels; no artificial upper cap. Also adjustable from the overlay toolbar (A− / A+).", "逻辑像素，不设上限；也可用悬浮工具条的 A− / A+ 调整。"),
            slider_num("fontSize", f.font_size, 6.0, 72.0, "px", cx),
            theme,
        ));
        type_rows.push(row(
            &t("Font Weight", "字重"),
            &t("Thin, Regular, Semi-Bold or Bold. Uses the Windows font family chosen below.", "细体、常规、半粗或粗体，使用下面选择的 Windows 已装字体。"),
            h_flex()
                .gap(px(4.))
                .child(self.floating_action("fl-w-300", t("Light", "细"), f.font_weight == 300, |s| s.font_weight = 300, cx))
                .child(self.floating_action("fl-w-400", t("Regular", "常规"), f.font_weight == 400, |s| s.font_weight = 400, cx))
                .child(self.floating_action("fl-w-600", t("Semi", "半粗"), f.font_weight == 600, |s| s.font_weight = 600, cx))
                .child(self.floating_action("fl-w-700", t("Bold", "粗"), f.font_weight == 700, |s| s.font_weight = 700, cx))
                .into_any_element(),
            theme,
        ));
        type_rows.push(row(
            &t("Letter Spacing", "字间距"),
            &t(
                "Extra space between characters as a percentage of the rendered glyph size; negative tightens, values above 100% are allowed. Scales together with auto-fit shrinking.",
                "字符间附加间距，按实际渲染字号的百分比计算；负值收紧，可超过 100%。自适应缩字时会一起等比缩小。",
            ),
            slider_num("letter", f.letter_spacing, -100.0, 100.0, "%", cx),
            theme,
        ));
        type_rows.push(row(
            &t("Line / Column Spacing", "行间距 / 列间距"),
            &t(
                "Space between lines (horizontal) or columns (vertical) as a percentage of the rendered glyph size; can exceed 100%.",
                "横排行距或竖排列距，按实际渲染字号的百分比计算；可超过 100%。",
            ),
            slider_num("lineGap", f.line_spacing, -100.0, 150.0, "%", cx),
            theme,
        ));
        type_rows.push(row(
            &t("Text Shadow (Photoshop-style)", "文字阴影（PS 风格）"),
            &t("Drop shadow under the glyphs, built like Photoshop's Drop Shadow: angle, distance, blur, size/spread, colour and opacity.", "字形下方的投影，参数与 Photoshop 的投影一致：角度、距离、模糊、大小/扩展、颜色与不透明度。"),
            self.floating_switch("shadow", f.shadow, theme, |s, next| s.shadow = next),
            theme,
        ));
        if f.shadow {
            type_rows.push(row(
                &t("Shadow Angle", "阴影角度"),
                &t("Degrees: 0 points right, 90 points down, 180 left, 270 up.", "角度：0 向右、90 向下、180 向左、270 向上。"),
                slider_num("shadowAngle", f.shadow_angle, 0.0, 360.0, "°", cx),
                theme,
            ));
            type_rows.push(row(
                &t("Shadow Distance", "阴影距离"),
                &t(
                    "Offset from the glyphs as a percentage of the rendered glyph size; can exceed 100%. Scales with auto-fit shrinking.",
                    "阴影相对字形的偏移距离，按实际渲染字号的百分比计算，可超过 100%；自适应缩字时同步缩放。",
                ),
                slider_num("shadowDist", f.shadow_distance, 0.0, 100.0, "%", cx),
                theme,
            ));
            type_rows.push(row(
                &t("Shadow Blur", "阴影模糊"),
                &t("Softening radius in pixels; 0 gives a hard edge, no upper cap.", "柔化半径（px）；0 为硬边，不设上限。"),
                slider_num("shadowBlur", f.shadow_blur, 0.0, 30.0, "px", cx),
                theme,
            ));
            type_rows.push(row(
                &t("Shadow Size", "阴影大小"),
                &t("Spread/scale of the shadow glyphs; 1.0 matches the text, no upper cap.", "阴影字形的大小/扩展；1.0 与文字同大，不设上限。"),
                slider_num("shadowSize", f.shadow_size, 0.0, 2.0, "×", cx),
                theme,
            ));
        }
        type_rows.push(row(
            &t("Text Outline (Stroke)", "文字描边"),
            &t("Outline around glyphs, independent of the container border.", "描在文字字形上，与容器边框是两个独立设置。"),
            self.floating_switch("text-stroke", f.text_stroke, theme, |s, next| s.text_stroke = next),
            theme,
        ));
        if f.text_stroke {
            type_rows.push(row(
                &t("Stroke Width", "描边粗细"),
                &t("Outline thickness in px; no upper cap.", "描边厚度（px），不设上限。"),
                slider_num("strokeW", f.stroke_width, 0.0, 12.0, "px", cx),
                theme,
            ));
        }
        type_rows.push(row(
            &t("Container Border", "容器边框"),
            &t("Drawn around the whole overlay while enabled, even when locked; independent of text outline.", "开启后在整块悬浮窗四周描边，锁定后依然显示；与文字描边相互独立。"),
            self.floating_switch("container-border", f.container_border, theme, |s, next| s.container_border = next),
            theme,
        ));
        if f.container_border {
            type_rows.push(row(
                &t("Container Border Width", "容器边框粗细"),
                &t("Border thickness in px; no upper cap.", "边框厚度（px），不设上限。"),
                slider_num("borderW", f.border_width, 0.0, 12.0, "px", cx),
                theme,
            ));
        }
        type_rows.push(row(
            &t("Corner Radius", "圆角"),
            &t("Roundedness of the overlay background/border in px; no upper cap.", "悬浮窗背景与边框的圆角（px），不设上限。"),
            slider_num("radius", f.corner_radius, 0.0, 48.0, "px", cx),
            theme,
        ));
        type_rows.push(row(
            &t("Horizontal Padding", "横向内边距"),
            &t("Space between the content box edge and the lyrics, in px; no upper cap.", "内容框边缘与歌词之间的横向留白（px），不设上限。"),
            slider_num("padX", f.padding_x, 0.0, 40.0, "px", cx),
            theme,
        ));
        type_rows.push(row(
            &t("Vertical Padding", "纵向内边距"),
            &t("Space above/below the lyrics, in px; no upper cap.", "歌词上下留白（px），不设上限。"),
            slider_num("padY", f.padding_y, 0.0, 40.0, "px", cx),
            theme,
        ));

        // ---- Colours & backgrounds ----
        let hsla_of = |hex: &str| -> Hsla {
            parse_hex_rgba(hex)
                .map(|[r, g, b, a]| {
                    rgba(((r as u32) << 24) | ((g as u32) << 16) | ((b as u32) << 8) | a as u32).into()
                })
                .unwrap_or_else(|| rgba(0x888888FF).into())
        };
        let hex_control = |key: &'static str, value: &str, cx: &mut Context<SettingsWindow>| -> AnyElement {
            let field = self
                .floating_inputs
                .get(key)
                .cloned()
                .map(|input| {
                    let field_w = (value.chars().count() as f32 * 8.2 + 42.0).clamp(84.0, 112.0);
                    flat_input_box(&input, field_w, theme)
                });
            // Fixed 6-colour palette + black + white. Positions never move;
            // the chosen slot gets a red ring so the selection is obvious.
            let normalized = normalize_hex_color(value).unwrap_or_default();
            const FIXED_PALETTE: [(&str, &str); 8] = [
                ("coral", "#FF6B6B"),
                ("gold", "#FFD166"),
                ("mint", "#6EE7B7"),
                ("sky", "#38BDF8"),
                ("violet", "#A78BFA"),
                ("pink", "#F472B6"),
                ("black", "#000000"),
                ("white", "#FFFFFF"),
            ];
            let mut swatches: Vec<AnyElement> = Vec::new();
            for (suffix, extra) in FIXED_PALETTE {
                let sel = normalized == extra;
                let hex = extra.to_string();
                swatches.push(
                    Button::new(SharedString::from(format!("fl-sw-{key}-{suffix}")))
                        .ghost()
                        .p_0()
                        .size(px(21.))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(5.))
                        .when(sel, |d| d.border_2().border_color(rgba(0xFF3B30FF)))
                        .child(
                            div()
                                .size(px(15.))
                                .rounded(px(3.))
                                .border_1()
                                .border_color(theme.border)
                                .bg(hsla_of(extra)),
                        )
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.apply_floating_color(key, hex.clone(), window, cx);
                        }))
                        .into_any_element(),
                );
            }
            h_flex()
                .gap(px(4.))
                .items_center()
                .children(swatches)
                .children(field)
                .into_any_element()
        };
        let hex_row = |key: &'static str, label: String, detail: String, value: &str, cx: &mut Context<SettingsWindow>| -> AnyElement {
            row(&label, &detail, hex_control(key, value, cx), theme)
        };
        display_rows.push(row(
            &t("Playback UI Auto-hide Delay", "播放页界面自动隐藏延迟"),
            &t("Seconds after the pointer stops moving or leaves the playback page before the top tabs and playback bar fade out (0–30 s; 0 = never hide).", "鼠标停止移动或移出播放页后，顶部标签和播放栏延迟多少秒自动淡出（0–30 秒；0 = 不自动隐藏）。"),
            num_input("npUiHide", "s", 84.0),
            theme,
        ));
        let mut color_rows: Vec<AnyElement> = Vec::new();
        let mut bar_rows: Vec<AnyElement> = Vec::new();
        let mut rhythm_rows: Vec<AnyElement> = Vec::new();
        let mut scheme_buttons: Vec<AnyElement> = Vec::new();
        for i in 0..6usize {
            let name = f
                .color_schemes
                .get(i)
                .map(|s| s.name.clone())
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(|| format!("{}", i + 1));
            let selected = f.active_scheme == i;
            scheme_buttons.push(
                Button::new(SharedString::from(format!("fl-scheme-{i}")))
                    .label(SharedString::from(name))
                    // Single-digit labels change width between ghost (regular)
                    // and primary (semibold) fonts, which shifted the whole row
                    // on every click; a fixed minimum keeps all six slots put.
                    .min_w(px(30.))
                    .when(selected, |b| b.primary())
                    .when(!selected, |b| b.ghost())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.apply_floating_scheme(i, window, cx);
                    }))
                    .into_any_element(),
            );
        }
        color_rows.push(row(
            &t("Colour Schemes", "配色方案"),
            &t(
                "Six independent schemes covering different hues (white, warm gold, cyan, pink, green, violet), named 1–6 in one row. Rename any of them below.",
                "六套覆盖不同色相的独立方案（白、暖金、青、粉、绿、紫），一排显示为 1–6。可在下方改名。",
            ),
            h_flex().flex_row().items_center().gap(px(4.)).children(scheme_buttons).into_any_element(),
            theme,
        ));
        color_rows.push(row(
            &t("Active Scheme Name", "当前方案名称"),
            &t("Rename the selected scheme. Empty names are ignored.", "修改当前选中方案的名称；空名称不会生效。"),
            num_input("schemeName", "", 180.0),
            theme,
        ));
let mut colorflow_rows: Vec<AnyElement> = Vec::new();
        let mut spacing_rows: Vec<AnyElement> = Vec::new();
        // ---- Progress & Volume Bars: two independent configurations ----
        {
            let is_vol = self.bar_edit_target == 1;
            let prefix = if is_vol { "v" } else { "p" };
            let cprefix = if is_vol { "vcol" } else { "pcol" };
            let mut tabs: Vec<AnyElement> = Vec::new();
            for (val, en, zh, id) in [
                (0u8, "Progress Bar", "进度条", "fl-bartab-p"),
                (1u8, "Volume Bar", "音量条", "fl-bartab-v"),
            ] {
                let selected = self.bar_edit_target == val;
                tabs.push(
                    Button::new(id)
                        .label(t(en, zh))
                        .when(selected, |b| b.primary())
                        .when(!selected, |b| b.ghost())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.bar_edit_target = val;
                            cx.notify();
                        }))
                        .into_any_element(),
                );
            }
            bar_rows.push(row(
                &t("Configure", "设置对象"),
                &t(
                    "Progress and volume bars are configured separately",
                    "进度条与音量条分别独立设置",
                ),
                h_flex().gap(px(4.)).items_center().children(tabs).into_any_element(),
                theme,
            ));
            let styles = [
                (FloatingBarStyle::Solid, "Minimal Rounded", "极简圆角"),
                (FloatingBarStyle::Square, "Minimal Square", "极简方条"),
                (FloatingBarStyle::Jelly, "Liquid Jelly", "液体果冻"),
                (FloatingBarStyle::Wave, "Wavy Slider · Material 3", "波浪滑块 · Material 3"),
                (FloatingBarStyle::WaveM2, "Wavy Slider · Material 2", "波浪滑块 · Material 2"),
                (FloatingBarStyle::Mosaic, "Mosaic", "马赛克"),
                (FloatingBarStyle::Segments, "Segments", "分段"),
                (FloatingBarStyle::Glow, "Neon Tube", "霓虹灯管"),
                (FloatingBarStyle::Bubbles, "Bubbles", "气泡"),
                (FloatingBarStyle::Aurora, "Luminous Flow · Aurora", "流光溢彩"),
            ];
            // 只有已安装的样式包才出现在样式列表里（极简圆角 / 极简方条始终内嵌）。
            let styles: Vec<_> = styles
                .into_iter()
                .filter(|(s, _, _)| crate::style_pack::bar_style_available(*s))
                .collect();
            let cur_style = if is_vol { f.volume_style } else { f.bar_style };
            let current_label = styles
                .iter()
                .find(|(s, _, _)| *s == cur_style)
                .map(|(_, en, zh)| t(en, zh))
                .unwrap_or_else(|| t("Minimal Rounded", "极简圆角"));
            let app_sel = self.app.clone();
            let menu = move |mut menu: gpui_kit::component::menu::PopupMenu,
                             _: &mut Window,
                             _: &mut Context<gpui_kit::component::menu::PopupMenu>| {
                for (style, en, zh) in styles.clone() {
                    let app = app_sel.clone();
                    menu = menu.item(
                        gpui_kit::component::menu::PopupMenuItem::new(t(en, zh))
                            .checked(style == cur_style)
                            .on_click(move |_, _, cx| {
                                let _ = app.update(cx, |view, cx| {
                                    view.update_floating(cx, |s| {
                                        if is_vol {
                                            s.volume_style = style;
                                        } else {
                                            s.bar_style = style;
                                        }
                                    });
                                });
                            }),
                    );
                }
                menu
            };
            let dropdown = Button::new(if is_vol { "fl-volstyle-dropdown" } else { "fl-barstyle-dropdown" })
                .label(SharedString::from(current_label.clone()))
                .icon(Icon::new(IconName::ChevronDown).size(px(12.)))
                .ghost()
                .dropdown_menu_with_anchor(gpui_kit::Anchor::BottomLeft, menu)
                .into_any_element();
            bar_rows.push(row(
                &t("Style", "样式"),
                &t(
                    "Pick this bar's own style. Minimal Rounded / Minimal Square are static clean fills; Liquid Jelly is the soft-edged, feathered liquid with rolling top, rising bubbles and multicolour iridescent glow; Wavy Slider Material 3 and Material 2 are faithful ports of mahozad/wavy-slider with their own reference parameter sets; Neon Tube is a layered real neon glow; Mosaic uses tile math; Bubbles draws no background plate; Luminous Flow (Aurora) is a self-designed vivid iridescent ribbon style built from cheap polygons.",
                    "为该条单独选择样式。极简圆角 / 极简方条是干净的静态填充；液体果冻是四周柔和羽化透明、顶部翻滚、底部冒泡、多色流动发光的液体；波浪滑块 Material 3 与 Material 2 按 mahozad/wavy-slider 两套参考原样移植，各有独立参数；霓虹灯管是分层真实霓虹辉光；马赛克用方块计算；气泡不画底板；流光溢彩是自研的绚丽流光彩带样式，只用少量多边形绘制、性能很轻。",
                ),
                h_flex().gap(px(8.)).items_center().child(dropdown).into_any_element(),
                theme,
            ));
            let thick_key = if is_vol { "volThick" } else { "barThick" };
            let spd_key = if is_vol { "volSpd" } else { "barSpd" };
            let amt_key = if is_vol { "volAmt" } else { "barAmt" };
            let thick_v = if is_vol { f.volume_thickness } else { f.bar_thickness };
            let spd_v = if is_vol { f.volume_speed } else { f.bar_speed };
            let amt_v = if is_vol { f.volume_intensity } else { f.bar_intensity };
            bar_rows.push(row(
                &t("Thickness", "粗细"),
                &t(
                    "Bar thickness in px, applies to EVERY style exactly as set (the styling footprint adapts so thumbs, glow and ripples are never clipped).",
                    "条体粗细（px），对所有样式都精确生效；样式会据它自适应自身占位，圆球、光晕、涟漪都不会被裁剪。",
                ),
                slider_num(thick_key, thick_v, 1.0, 90.0, "px", cx),
                theme,
            ));
            if crate::floating_params::style_uses_speed(cur_style) {
                bar_rows.push(row(
                    &t("Speed", "速度"),
                    &t("Animation speed multiplier for this style.", "当前样式的动画速度倍率。"),
                    slider_num(spd_key, spd_v, 0.0, 4.0, "x", cx),
                    theme,
                ));
            }
            if crate::floating_params::style_uses_intensity(cur_style) {
                bar_rows.push(row(
                    &t("Intensity", "强度"),
                    &t("Effect strength (glow / bubbles / liquid energy) for this style; hidden when a style does not use it.", "当前样式的特效强度（辉光 / 气泡 / 液体能量）；样式用不到时不显示。"),
                    slider_num(amt_key, amt_v, 0.0, 3.0, "x", cx),
                    theme,
                ));
            }

            // Style-specific numeric / fixed-choice parameters.
            let mut sparams: Vec<AnyElement> = Vec::new();
            for def in crate::floating_params::bar_param_defs(cur_style) {
                let label = t(def.en, def.zh);
                let lookup = format!("{prefix}:{}", def.key);
                let key_opt = self.floating_inputs.keys().copied().find(|k| *k == lookup.as_str());
                let control: AnyElement = if !def.options.is_empty() {
                    let cur_val = crate::floating_params::pval(
                        if is_vol { &f.vol_params } else { &f.bar_params },
                        def.key,
                    )
                    .round() as usize;
                    let mut btns: Vec<AnyElement> = Vec::new();
                    for (i, (en, zh)) in def.options.iter().enumerate() {
                        let selected = cur_val == i;
                        let app = self.app.clone();
                        let pkey = def.key.to_string();
                        let id = format!("fl-bp-{prefix}-{}-{i}", def.key.replace('.', "-"));
                        btns.push(
                            Button::new(SharedString::from(id))
                                .label(t(en, zh))
                                .when(selected, |b| b.primary())
                                .when(!selected, |b| b.ghost())
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    let _ = app.update(cx, |view, cx| {
                                        view.update_floating(cx, |s| {
                                            let map = if is_vol { &mut s.vol_params } else { &mut s.bar_params };
                                            map.insert(pkey.clone(), i as f32);
                                        });
                                    });
                                    cx.notify();
                                }))
                                .into_any_element(),
                        );
                    }
                    h_flex().flex_wrap().gap(px(4.)).items_center().children(btns).into_any_element()
                } else if let Some(key) = key_opt {
                    let cur = crate::floating_params::pval(
                        if is_vol { &f.vol_params } else { &f.bar_params },
                        def.key,
                    );
                    h_flex()
                        .w_full()
                        .justify_end()
                        .gap(px(8.))
                        .items_center()
                        .child(self.fl_slider(key, cur, def.min, def.max, cx))
                        .child(num_input_fixed(key, def.unit))
                        .into_any_element()
                } else {
                    div().into_any_element()
                };
                let unit_txt = if def.unit.is_empty() { String::new() } else { format!(" {}", def.unit) };
                let detail = if def.integer || !def.options.is_empty() {
                    format!("{:.0} – {:.0}{} · {}", def.min, def.max, unit_txt, t("exact value type-able", "可输入精确数值"))
                } else if def.max <= 1.0 && def.min >= 0.0 {
                    format!("{:.2} – {:.2}{} · {}", def.min, def.max, unit_txt, t("slider + exact input", "滑杆 + 精确输入"))
                } else {
                    format!("≥ {:.2}{} · {} ({} {:.0})", def.min, unit_txt, t("no upper cap — type any larger value", "不设上限，可输入任意更大值"), t("slider default scale", "滑杆默认量程"), def.max)
                };
                sparams.push(row(&label, &detail, control, theme));
            }
            {
                let app = self.app.clone();
                let pfx = crate::floating_params::style_key(cur_style).to_string();
                sparams.push(row(
                    &t("Reset Style Parameters", "重置样式参数"),
                    &t(
                        "Restore every parameter and colour override of this style to its default.",
                        "把当前样式的全部参数与专属颜色覆盖恢复为默认值。",
                    ),
                    Button::new(SharedString::from(format!("fl-bp-reset-{prefix}")))
                        .label(t("Reset Style", "重置样式"))
                        .ghost()
                        .on_click(cx.listener(move |this, _, window, cx| {
                            let pfx = pfx.clone();
                            let _ = app.update(cx, |view, cx| {
                                view.update_floating(cx, |s| {
                                    let (pm, cm) = if is_vol {
                                        (&mut s.vol_params, &mut s.vol_colors)
                                    } else {
                                        (&mut s.bar_params, &mut s.bar_colors)
                                    };
                                    pm.retain(|k, _| !k.starts_with(&pfx));
                                    cm.retain(|k, _| !k.starts_with(&pfx));
                                });
                            });
                            this.refresh_floating_inputs(window, cx);
                            cx.notify();
                        }))
                        .into_any_element(),
                    theme,
                ));
            }
            // Style-specific colour overrides: the user explicitly chooses
            // "General Colour" OR "Style Dedicated Colour"; only the chosen
            // source is shown and applied, so the two can never fight.
            let mut scolors: Vec<AnyElement> = Vec::new();
            let colors_map = if is_vol { &f.vol_colors } else { &f.bar_colors };
            let src_map_now = if is_vol { &f.vol_color_source } else { &f.bar_color_source };
            let skey = crate::floating_params::style_key(cur_style).to_string();
            let cur_src = src_map_now.get(&skey).copied().unwrap_or(0);
            let cdefs = crate::floating_params::bar_color_defs(cur_style);
            if !cdefs.is_empty() {
                let app_a = self.app.clone();
                let app_b = self.app.clone();
                let sk_a = skey.clone();
                let sk_b = skey.clone();
                let src_btns = h_flex()
                    .flex_wrap()
                    .gap(px(4.))
                    .items_center()
                    .child(
                        Button::new(SharedString::from(format!("fl-bcsrc-general-{prefix}")))
                            .label(t("General Colour", "通用颜色"))
                            .when(cur_src == 0, |b| b.primary())
                            .when(cur_src != 0, |b| b.ghost())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                let sk = sk_a.clone();
                                let _ = app_a.update(cx, |view, cx| {
                                    view.update_floating(cx, |s| {
                                        let map = if is_vol { &mut s.vol_color_source } else { &mut s.bar_color_source };
                                        map.insert(sk.clone(), 0);
                                    });
                                });
                                this.refresh_floating_inputs(window, cx);
                                cx.notify();
                            }))
                            .into_any_element(),
                    )
                    .child(
                        Button::new(SharedString::from(format!("fl-bcsrc-dedicated-{prefix}")))
                            .label(t("Style Dedicated Colour", "样式专属颜色"))
                            .when(cur_src == 1, |b| b.primary())
                            .when(cur_src != 1, |b| b.ghost())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                let sk = sk_b.clone();
                                let _ = app_b.update(cx, |view, cx| {
                                    view.update_floating(cx, |s| {
                                        // Seed every dedicated slot with this
                                        // style's own macaron defaults so the
                                        // dedicated source is complete on first
                                        // click and never waits on general mode.
                                        let (src_map, col_map) = if is_vol {
                                            (&mut s.vol_color_source, &mut s.vol_colors)
                                        } else {
                                            (&mut s.bar_color_source, &mut s.bar_colors)
                                        };
                                        for cd in crate::floating_params::bar_color_defs(cur_style) {
                                            col_map.entry(cd.key.to_string()).or_insert_with(|| {
                                                crate::floating_params::default_style_color(cd.key).to_string()
                                            });
                                        }
                                        src_map.insert(sk.clone(), 1);
                                    });
                                });
                                this.refresh_floating_inputs(window, cx);
                                cx.notify();
                            }))
                            .into_any_element(),
                    )
                    .into_any_element();
                scolors.push(row(
                    &t("Colour Source", "颜色来源"),
                    &t(
                        "General Colour follows the Bar Colour Mode above (played / unplayed / gradient / flow / custom / script). Style Dedicated Colour uses only the per-style colours below and ignores the general mode. Only the selected source is shown and used.",
                        "通用颜色：完全跟随上方“进度条颜色模式”（播放色 / 未播放色 / 彩色渐变 / 彩色流转 / 自定义 / 脚本）。样式专属颜色：只使用下方当前样式的专属颜色，忽略通用模式。选了哪一种就只显示、只生效哪一种。",
                    ),
                    src_btns,
                    theme,
                ));
            }
            if cur_src == 1 && !cdefs.is_empty() {
            for cdef in cdefs {
                let label = format!("{} · {}", current_label, t(cdef.en, cdef.zh));
                let lookup = format!("{cprefix}:{}", cdef.key);
                let key_opt = self.floating_inputs.keys().copied().find(|k| *k == lookup.as_str());
                let val = colors_map.get(cdef.key).cloned().unwrap_or_default();
                let mut ctrl: Vec<AnyElement> = Vec::new();
                let val = if val.trim().is_empty() {
                    crate::floating_params::default_style_color(cdef.key).to_string()
                } else {
                    val
                };
                if let Some(key) = key_opt {
                    ctrl.push(hex_control(key, &val, cx));
                }
                let app = self.app.clone();
                let ck = cdef.key.to_string();
                ctrl.push(
                    Button::new(SharedString::from(format!(
                        "fl-bpc-auto-{prefix}-{}",
                        cdef.key.replace('.', "-")
                    )))
                    .label(t("Auto", "自动"))
                    .ghost()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let ck = ck.clone();
                        let _ = app.update(cx, |view, cx| {
                            view.update_floating(cx, |s| {
                                let map = if is_vol { &mut s.vol_colors } else { &mut s.bar_colors };
                                map.remove(&ck);
                            });
                        });
                        this.refresh_floating_inputs(window, cx);
                        cx.notify();
                    }))
                    .into_any_element(),
                );
                scolors.push(row(
                    &label,
                    &t(
                        "Empty / Auto inherits the bar colour mode; pick a swatch or type #RRGGBB to override only this style's colour.",
                        "留空或点“自动”即沿用进度条颜色模式；点击色块或输入 #RRGGBB 可只覆盖当前样式的该颜色。",
                    ),
                    h_flex().flex_wrap().gap(px(4.)).items_center().children(ctrl).into_any_element(),
                    theme,
                ));
            }
            } else if !cdefs.is_empty() {
                scolors.push(row(
                    &t("General Colour in use", "正在使用通用颜色"),
                    &t(
                        "The colours below are hidden because General Colour is selected above; switch to Style Dedicated Colour to show and edit the per-style colours.",
                        "当前选择了“通用颜色”，专属颜色项已隐藏；点击上方“样式专属颜色”即可显示并调整当前样式的专属颜色。",
                    ),
                    div().into_any_element(),
                    theme,
                ));
            }
            // Colour model (no rainbow flow for bars).
            let mut mode_rows: Vec<AnyElement> = Vec::new();
            let cur_mode = if is_vol { f.volume_color_mode } else { f.bar_color_mode };
            let uses_dedicated = cur_src == 1 && !cdefs.is_empty();
            let mut mode_btns: Vec<AnyElement> = Vec::new();
            if uses_dedicated {
                mode_rows.push(row(
                    &t("Style Dedicated Colour in use", "正在使用样式专属颜色"),
                    &t(
                        "General colour mode is inactive and hidden while Style Dedicated Colour is selected. Switch back to General Colour in the Style Colours section above to use Played / Unplayed / Colour Gradient / Colour Flow / Custom / Script again.",
                        "当前选用了“样式专属颜色”，通用颜色模式不生效且已隐藏。若要重新使用播放色 / 未播放色 / 彩色渐变 / 彩色流转 / 自定义 / 脚本，请在上方“样式专属颜色”处切回“通用颜色”。",
                    ),
                    div().into_any_element(),
                    theme,
                ));
            } else {
            for (mode, en, zh) in [
                (FloatingBarColorMode::FollowText, "Played Colour", "播放色"),
                (FloatingBarColorMode::Unplayed, "Unplayed Colour", "未播放色"),
                (FloatingBarColorMode::Gradient, "Colour Gradient", "彩色渐变"),
                (FloatingBarColorMode::Rainbow, "Colour Flow", "彩色流转"),
                (FloatingBarColorMode::Custom, "Custom", "自定义"),
                (FloatingBarColorMode::Script, "Gradient Script", "色标渐变脚本"),
            ] {
                let selected = cur_mode == mode;
                let app = self.app.clone();
                mode_btns.push(
                    Button::new(SharedString::from(format!("fl-barmode-{prefix}-{mode:?}")))
                        .label(t(en, zh))
                        .w(px(143.))
                        .justify_center()
                        .when(selected, |b| b.primary())
                        .when(!selected, |b| b.ghost())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            let _ = app.update(cx, |view, cx| {
                                view.update_floating(cx, |s| {
                                    if is_vol {
                                        s.volume_color_mode = mode;
                                    } else {
                                        s.bar_color_mode = mode;
                                    }
                                });
                            });
                            this.refresh_floating_inputs(window, cx);
                            cx.notify();
                        }))
                        .into_any_element(),
                );
            }
            mode_rows.push(row(
                &t("Bar Colour Mode", "进度条颜色模式"),
                &t(
                    "Colour Gradient = static hue spread along the whole bar. Colour Flow = the same spread with hue / saturation / lightness drifting over time. Both use the shared Colour Flow Parameters section and are adapted per style so the full colour range is visible across any fill length.",
                    "彩色渐变＝沿整条展示静态色相渐变；彩色流转＝同样展示完整色域，但色相 / 饱和度 / 明度会随时间偏移。两者共用独立的“彩色流转 / 彩色渐变参数”分区，并按每个样式适配，任何进度长度都能看到完整颜色范围。",
                ),
                h_flex().flex_wrap().gap(px(4.)).items_center().children(mode_btns).into_any_element(),
                theme,
            ));
            let custom_key = if is_vol { "volCustom" } else { "barCustom" };
            let custom_val = if is_vol { f.volume_custom_color.clone() } else { f.bar_custom_color.clone() };
            if cur_mode == FloatingBarColorMode::Custom {
                mode_rows.push(hex_row(
                    custom_key,
                    t("Custom Bar Colour", "自定义进度条颜色"),
                    t("Used when the bar colour mode is Custom.", "进度条颜色选择“自定义”时使用。"),
                    &custom_val,
                cx));
            }
            let script_input = if is_vol { "volScript" } else { "barScript" };
            if cur_mode == FloatingBarColorMode::Script {
            mode_rows.push(row(
                &t("Bar Gradient Script", "进度条渐变脚本"),
                &t(
                    "Comma-separated stops `position:#RRGGBB` (0–1); static colour-stop gradient along the bar (does not move over time). The separate Colour Gradient / Colour Flow modes above are driven by the shared HSL settings instead.",
                    "逗号分隔色标 `位置:#RRGGBB`（0–1）；沿整条的静态色标渐变（不随时间移动）。上方的“彩色渐变 / 彩色流转”模式则由共用的 HSL 参数驱动。",
                ),
                div()
                    .w(px(300.))
                    .child(flat_field(
                        Input::new(self.floating_inputs.get(script_input).expect("bar script input"))
                            .w_full()
                            .text_size(px(12.))
                            .text_align(TextAlign::Center),
                        theme,
                    ))
                    .into_any_element(),
                theme,
            ));
            }
            }
            bar_rows.push(floating_section(
                "barmode",
                t("Bar Colours", "进度条颜色"),
                mode_rows,
                self.floating_collapsed.contains("barmode"),
                theme,
                cx,
            ));

            // Track background (off by default).
            let mut track_rows: Vec<AnyElement> = Vec::new();
            let track_key = if is_vol { "volTrack" } else { "barTrack" };
            let track_val = if is_vol { f.volume_track_color.clone() } else { f.bar_track_color.clone() };
            let op_key = if is_vol { "volTrackOp" } else { "barTrackOp" };
            track_rows.push(hex_row(
                track_key,
                t("Track Background Colour", "进度条底色"),
                t(
                    "Only visible when the track opacity below is above 0%.",
                    "仅当下方底色不透明度大于 0% 时显示。",
                ),
                &track_val,
            cx));
            track_rows.push(row(
                &t("Track Background Opacity", "进度条底色不透明度"),
                &t(
                    "0% draws no background at all (default). Raise it to draw the opt-in background plate; for Wavy Slider the inactive track / stop dot are part of the native style itself and always follow the track colour override below.",
                    "0% 时不绘制任何底色（默认）；调高即可开启可调底色。波浪滑块的未播放轨道 / 终点圆点是该样式本身的组成部分，始终按轨道颜色绘制。",
                ),
                slider_num(
                    op_key,
                    if is_vol { f.volume_track_opacity } else { f.bar_track_opacity } * 100.0,
                    0.0,
                    100.0,
                    "%",
                    cx,
                ),
                theme,
            ));
            bar_rows.push(floating_section(
                "bartrack",
                t("Track Background", "进度条底色"),
                track_rows,
                self.floating_collapsed.contains("bartrack"),
                theme,
                cx,
            ));
            bar_rows.push(floating_section(
                "barparams",
                format!("{} · {}", t("Style Parameters", "样式专属参数"), current_label),
                sparams,
                self.floating_collapsed.contains("barparams"),
                theme,
                cx,
            ));

            if !scolors.is_empty() {
                bar_rows.push(floating_section(
                    "barcolors",
                    format!("{} · {}", t("Style Colours", "样式专属颜色"), current_label),
                    scolors,
                    self.floating_collapsed.contains("barcolors"),
                    theme,
                    cx,
                ));
            }

        // Shared Colour Flow / Colour Gradient tuning (used by every bar
            // style and by the rhythm strip). Built as its own top-level
            // section AFTER Rhythm so the shared hierarchy is explicit.
            let flow_defs: [(&'static str, &'static str, &'static str, &'static str, f32, f32, f32); 8] = [
                ("flowHue", "Base Hue", "基础色相", "°", 0.0, 360.0, f.flow_hue),
                ("flowSat", "Saturation", "饱和度", "%", 0.0, 100.0, f.flow_sat),
                ("flowLight", "Lightness", "明度", "%", 0.0, 100.0, f.flow_light),
                ("flowPos", "Colour Position Offset", "颜色位置偏移", "°", 0.0, 360.0, f.flow_pos),
                ("flowSpread", "Hue Turns Across Full Bar", "整条色域跨度（圈数）", "×", 0.0, 4.0, f.flow_spread),
                ("flowHueSpeed", "Hue Drift Speed", "色相随时间偏移速度", "°/s", 0.0, 180.0, f.flow_hue_speed),
                ("flowSatSpeed", "Saturation Drift Speed", "饱和度随时间偏移速度", "%/s", 0.0, 100.0, f.flow_sat_speed),
                ("flowLightSpeed", "Lightness Drift Speed", "明度随时间偏移速度", "%/s", 0.0, 100.0, f.flow_light_speed),
            ];
            // 基础色相 / 饱和度 / 明度合并为一行三格（与主题色偏差同款三输入框布局，不再拆成三行滑杆）。
            colorflow_rows.push(row(
                &t("Base Colour (H / S / L)", "基础颜色（色相 / 饱和度 / 明度）"),
                &t(
                    "Base hue (° 0–360), saturation (%) and lightness (%) shared by Colour Gradient and Colour Flow on the progress bar, volume bar and rhythm strip.",
                    "基础色相（° 0–360）、饱和度（%）、明度（%）：进度条、音量条、律动条的“彩色渐变 / 彩色流转”共用，三个输入框并排一行。",
                ),
                h_flex()
                    .gap(px(6.))
                    .items_center()
                    .child(num_input("flowHue", "°", 74.0))
                    .child(num_input("flowSat", "%", 74.0))
                    .child(num_input("flowLight", "%", 74.0))
                    .into_any_element(),
                theme,
            ));
            // 色相 / 饱和度 / 明度随时间偏移速度也合并为一行三格，
            // 与上面的基础颜色三格保持同一种控件布局。
            colorflow_rows.push(row(
                &t(
                    "Colour Drift Speeds (H / S / L)",
                    "颜色随时间偏移速度（色相 / 饱和度 / 明度）",
                ),
                &t(
                    "Per-second drift speeds for hue (°/s), saturation (%/s) and lightness (%/s), used by Colour Flow on every bar and the rhythm strip. Values stay proportional and have no upper cap: type any larger value in a box.",
                    "彩色流转时色相（°/s）、饱和度（%/s）、明度（%/s）每秒的偏移速度，进度条、音量条与律动条共用。三个输入框并排一行；不设上限，可在输入框里输入任意更大值。",
                ),
                h_flex()
                    .gap(px(4.))
                    .items_center()
                    .child(num_input("flowHueSpeed", "°/s", 74.0))
                    .child(num_input("flowSatSpeed", "%/s", 74.0))
                    .child(num_input("flowLightSpeed", "%/s", 74.0))
                    .into_any_element(),
                theme,
            ));
            for (k, en, zh, unit, min, soft, val) in flow_defs.into_iter().skip(3).take(2) {
                colorflow_rows.push(row(
                    &t(en, zh),
                    &t(
                        "Shared by Colour Gradient and Colour Flow on the progress bar, volume bar and rhythm strip. Float values have no upper cap: the slider is only a starting scale; type any larger value in the box.",
                        "进度条、音量条、律动条的“彩色渐变”和“彩色流转”共用这里的参数。浮点数值不设上限：滑杆只是默认量程，可在输入框里输入任意更大值。",
                    ),
                    h_flex()
                        .w_full()
                        .justify_end()
                        .gap(px(8.))
                        .items_center()
                        .child(self.fl_slider(k, val, min, soft, cx))
                        .child(num_input_fixed(k, unit))
                        .into_any_element(),
                    theme,
                ));
            }

            // Unified, individually adjustable group spacing.
            for (k, en, zh, val) in [
                ("barGap", "Progress ↔ Volume Bar Gap", "进度条 ↔ 音量条间距", f.bar_gap),
                ("toolbarGap", "Bars ↔ Toolbar Gap", "进度/音量条 ↔ 工具条间距", f.toolbar_gap),
                ("rhythmGap", "Rhythm Strip ↔ Neighbour Gap", "律动条 ↔ 相邻区块间距", f.rhythm_gap),
            ] {
                spacing_rows.push(row(
                    &t(en, zh),
                    &t(
                        "Logical pixels, no upper cap (slider 0–40 is just the default scale). Reserved size and painted layout use the exact same gap, so blocks never overlap.",
                        "逻辑像素，不设上限（滑杆 0–40 只是默认量程）。预留尺寸与实际绘制使用同一个间距，保证不会重叠或漂移。",
                    ),
                    h_flex()
                        .w_full()
                        .justify_end()
                        .gap(px(8.))
                        .items_center()
                        .child(self.fl_slider(k, val, 0.0, 40.0, cx))
                        .child(num_input_fixed(k, "px"))
                        .into_any_element(),
                    theme,
                ));
            }

        }

        // ---- Independent rhythm strip ----
        {
            rhythm_rows.push(row(
                &t("Rhythm Visualiser", "独立律动条"),
                &t(
                    "A separate decorative strip driven by the real spectrum (lowest pitch at the bottom/left, highest at the top/right). It is the ONLY place with music rhythm: the progress and volume bars never react to the beat. When the toolbar is on the left/top the bars grow out of the edge facing the toolbar so that edge stays a straight line, and vice versa.",
                    "独立装饰条，由真实频谱驱动（最低音在下/左，最高音在上/右）。只有这里有音乐律动，进度条与音量条不随节拍跳动。工具条在左/上时，律动柱从靠近工具条的一侧长出，使该侧始终保持一条直线；反之亦然。",
                ),
                self.floating_switch("rhythmOn", f.rhythm_enabled, theme, |s, next| s.rhythm_enabled = next),
                theme,
            ));
            let rstyles = [
                (FloatingRhythmStyle::Bars, "Pitch Spectrum (Follow / Mirror)", "音阶频谱（跟随 / 镜像）"),
                (FloatingRhythmStyle::Wave, "Aurora Ribbon", "声浪绸带"),
                (FloatingRhythmStyle::Dots, "Spectrum Beads", "音阶珠链"),
            ];
            // 律动样式全部来自插件包；只列出已安装的。
            let rstyles: Vec<_> = rstyles
                .into_iter()
                .filter(|(s, _, _)| crate::style_pack::rhythm_style_available(*s))
                .collect();
            let cur_r = f.rhythm_style;
            let rlabel = rstyles
                .iter()
                .find(|(s, _, _)| *s == cur_r)
                .map(|(_, en, zh)| t(en, zh))
                .unwrap_or_else(|| t("Pitch Spectrum", "音阶频谱"));
            let app_sel = self.app.clone();
            let rmenu = move |mut menu: gpui_kit::component::menu::PopupMenu,
                              _: &mut Window,
                              _: &mut Context<gpui_kit::component::menu::PopupMenu>| {
                for (style, en, zh) in rstyles.clone() {
                    let app = app_sel.clone();
                    menu = menu.item(
                        gpui_kit::component::menu::PopupMenuItem::new(t(en, zh))
                            .checked(style == cur_r)
                            .on_click(move |_, _, cx| {
                                let _ = app.update(cx, |view, cx| {
                                    view.update_floating(cx, |s| s.rhythm_style = style);
                                });
                            }),
                    );
                }
                menu
            };
            let rdropdown = Button::new("fl-rhythmstyle-dropdown")
                .label(SharedString::from(rlabel.clone()))
                .icon(Icon::new(IconName::ChevronDown).size(px(12.)))
                .ghost()
                .dropdown_menu_with_anchor(gpui_kit::Anchor::BottomLeft, rmenu)
                .into_any_element();
            rhythm_rows.push(row(
                &t("Rhythm Style", "律动样式"),
                &t(
                    "Pitch Spectrum unifies the old pitch spectrum and mirrored radial EQ into ONE visualiser: its “Growth Origin” parameter chooses Follow Toolbar, Opposite Side, or Center (Mirror). Aurora Ribbon is a soft mirrored ribbon; Spectrum Beads is a rectangular-stem bead chain with adjustable stem roundness and bead shape. Each style has its own detailed parameters below.",
                    "音阶频谱已经把原来的“音阶频谱”和“径向/镜像律动”合并成同一种东西：用“生长方向”参数选择跟随工具条、反向跟随或居中镜像。声浪绸带是对称声浪；音阶珠链是长方形细棍加珠粒，可调细棍倒角与珠粒形状。每种样式都有各自的详细参数。",
                ),
                h_flex().gap(px(8.)).items_center().child(rdropdown).into_any_element(),
                theme,
            ));
            rhythm_rows.push(row(
                &t("Width", "宽度"),
                &t("Rhythm band thickness (also the strip width when vertical) in px; no upper cap.", "律动带粗细（竖排时即律动条宽度）px，不设上限。"),
                slider_num("rhythmH", f.rhythm_height, 4.0, 90.0, "px", cx),
                theme,
            ));
            rhythm_rows.push(row(
                &t("Speed", "速度"),
                &t("Animation speed multiplier.", "动画速度倍率。"),
                slider_num("rhythmSpd", f.rhythm_speed, 0.0, 5.0, "x", cx),
                theme,
            ));
            rhythm_rows.push(row(
                &t("Intensity", "强度"),
                &t("Amplitude strength of the spectrum bands.", "频谱律动的起伏幅度强度。"),
                slider_num("rhythmAmt", f.rhythm_intensity, 0.0, 5.0, "x", cx),
                theme,
            ));
            rhythm_rows.push(row(
                &t("Curve / Contrast (Gamma)", "曲线 / 对比度（Gamma）"),
                &t(
                    "Power curve applied to the normalised spectrum before amplitude scaling. Below 1 makes quiet bands smaller and peaks much taller; above 1 flattens peaks and lifts the baseline. Default 1.0.",
                    "归一化频谱的幂曲线：小于 1 时小起伏更小、大起伏更大（对比更强）；大于 1 时压平峰值、抬高基础起伏。默认 1.0，不设上限。",
                ),
                slider_num("rhythmCurve", f.rhythm_contrast, 0.1, 3.0, "×", cx),
                theme,
            ));
            let mut rparams: Vec<AnyElement> = Vec::new();
            for def in crate::floating_params::rhythm_param_defs(cur_r) {
                let label = t(def.en, def.zh);
                let lookup = format!("r:{}", def.key);
                let key_opt = self.floating_inputs.keys().copied().find(|k| *k == lookup.as_str());
                let control: AnyElement = if !def.options.is_empty() {
                    let cur_val = crate::floating_params::pval(&f.rhythm_params, def.key).round() as usize;
                    let mut btns: Vec<AnyElement> = Vec::new();
                    for (i, (en, zh)) in def.options.iter().enumerate() {
                        let selected = cur_val == i;
                        let app = self.app.clone();
                        let pkey = def.key.to_string();
                        let id = format!("fl-rp-{}-{i}", def.key.replace('.', "-"));
                        btns.push(
                            Button::new(SharedString::from(id))
                                .label(t(en, zh))
                                .when(selected, |b| b.primary())
                                .when(!selected, |b| b.ghost())
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    let _ = app.update(cx, |view, cx| {
                                        view.update_floating(cx, |s| {
                                            s.rhythm_params.insert(pkey.clone(), i as f32);
                                        });
                                    });
                                    cx.notify();
                                }))
                                .into_any_element(),
                        );
                    }
                    h_flex().flex_wrap().gap(px(4.)).items_center().children(btns).into_any_element()
                } else if let Some(key) = key_opt {
                    let cur = crate::floating_params::pval(&f.rhythm_params, def.key);
                    h_flex()
                        .w_full()
                        .justify_end()
                        .gap(px(8.))
                        .items_center()
                        .child(self.fl_slider(key, cur, def.min, def.max, cx))
                        .child(num_input_fixed(key, def.unit))
                        .into_any_element()
                } else {
                    div().into_any_element()
                };
                let unit_txt = if def.unit.is_empty() { String::new() } else { format!(" {}", def.unit) };
                let detail = if def.integer || !def.options.is_empty() {
                    format!("{:.0} – {:.0}{} · {}", def.min, def.max, unit_txt, t("exact value type-able", "可输入精确数值"))
                } else {
                    format!("≥ {:.2}{} · {} ({} {:.0})", def.min, unit_txt, t("no upper cap — type any larger value", "不设上限，可输入任意更大值"), t("slider default scale", "滑杆默认量程"), def.max)
                };
                rparams.push(row(&label, &detail, control, theme));
            }
            {
                let app = self.app.clone();
                let pfx = crate::floating_params::rhythm_style_key(cur_r).to_string();
                rparams.push(row(
                    &t("Reset Style Parameters", "重置样式参数"),
                    &t("Restore every parameter of this rhythm style to its default.", "把当前律动样式的全部参数恢复为默认值。"),
                    Button::new("fl-rp-reset")
                        .label(t("Reset Style", "重置样式"))
                        .ghost()
                        .on_click(cx.listener(move |this, _, window, cx| {
                            let pfx = pfx.clone();
                            let _ = app.update(cx, |view, cx| {
                                view.update_floating(cx, |s| {
                                    s.rhythm_params.retain(|k, _| !k.starts_with(&pfx));
                                });
                            });
                            this.refresh_floating_inputs(window, cx);
                            cx.notify();
                        }))
                        .into_any_element(),
                    theme,
                ));
            }
            let mut rcolor_rows: Vec<AnyElement> = Vec::new();
            let mut rmodes: Vec<AnyElement> = Vec::new();
            for (mode, en, zh) in [
                (FloatingBarColorMode::FollowText, "Played Colour", "播放色"),
                (FloatingBarColorMode::Unplayed, "Unplayed Colour", "未播放色"),
                (FloatingBarColorMode::Gradient, "Colour Gradient", "彩色渐变"),
                (FloatingBarColorMode::Rainbow, "Colour Flow", "彩色流转"),
                (FloatingBarColorMode::Custom, "Custom", "自定义"),
                (FloatingBarColorMode::Script, "Gradient Script", "色标渐变脚本"),
            ] {
                let selected = f.rhythm_color_mode == mode;
                let app = self.app.clone();
                rmodes.push(
                    Button::new(SharedString::from(format!("fl-rmode-{mode:?}")))
                        .label(t(en, zh))
                        .w(px(143.))
                        .justify_center()
                        .when(selected, |b| b.primary())
                        .when(!selected, |b| b.ghost())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            let _ = app.update(cx, |view, cx| {
                                view.update_floating(cx, |s| s.rhythm_color_mode = mode);
                            });
                            this.refresh_floating_inputs(window, cx);
                            cx.notify();
                        }))
                        .into_any_element(),
                );
            }
            rcolor_rows.push(row(
                &t("Rhythm Colour", "律动颜色"),
                &t(
                    "Played / Unplayed lyric colours, Colour Gradient (static), Colour Flow (animated hue/sat/lightness drift), one custom colour, or a static colour-stop script. Colour Gradient and Colour Flow share the shared Colour Flow Parameters section and show the full colour range across the whole strip.",
                    "播放色 / 未播放色歌词色、彩色渐变（静态）、彩色流转（色相/饱和度/明度随时间偏移）、自定义颜色或静态色标渐变脚本。彩色渐变与彩色流转共用独立的“彩色流转 / 彩色渐变参数”分区，并在整条律动带上呈现完整色域。",
                ),
                h_flex().flex_wrap().gap(px(4.)).items_center().children(rmodes).into_any_element(),
                theme,
            ));
            if f.rhythm_color_mode == FloatingBarColorMode::Custom {
                rcolor_rows.push(hex_row(
                    "rhythmCustom",
                    t("Custom Rhythm Colour", "自定义律动颜色"),
                    t("Used when the rhythm colour mode is Custom.", "律动颜色选择“自定义”时使用。"),
                    &f.rhythm_custom_color,
                cx));
            }
            if f.rhythm_color_mode == FloatingBarColorMode::Script {
                rcolor_rows.push(row(
                    &t("Rhythm Gradient Script", "律动渐变脚本"),
                    &t(
                        "Stops `position:#RRGGBB` separated by commas (0–1); a static colour-stop gradient across the whole strip.",
                        "逗号分隔色标 `位置:#RRGGBB`（0–1）；整条律动带使用静态色标渐变。",
                    ),
                    div()
                        .w(px(300.))
                        .child(flat_field(
                            Input::new(self.floating_inputs.get("rhythmScript").expect("rhythmScript input"))
                                .w_full()
                                .text_size(px(12.))
                                .text_align(TextAlign::Center),
                            theme,
                        ))
                        .into_any_element(),
                    theme,
                ));
            }
            rhythm_rows.push(floating_section(
                "rhythmcolors",
                t("Rhythm Colours", "律动颜色"),
                rcolor_rows,
                self.floating_collapsed.contains("rhythmcolors"),
                theme,
                cx,
            ));
            rhythm_rows.push(floating_section(
                "rhythmparams",
                format!("{} · {}", t("Rhythm Style Parameters", "律动专属参数"), rlabel),
                rparams,
                self.floating_collapsed.contains("rhythmparams"),
                theme,
                cx,
            ));

        }
        color_rows.push(hex_row(
            "played",
            t("Played Colour", "已播放颜色"),
            t("Custom hex #RRGGBB for the active scheme.", "当前方案的自定义十六进制色号 #RRGGBB。"),
            &f.played_color,
        cx));
        color_rows.push(hex_row(
            "unplayed",
            t("Unplayed Colour", "未播放颜色"),
            "#RRGGBB".into(),
            &f.unplayed_color,
        cx));
        color_rows.push(row(
            &t("Played Opacity", "已播放不透明度"),
            &t("Percentage 0–100; use the slider or type any value.", "百分比 0–100，可拖滑杆或直接输入。"),
            slider_num("opPlayed", f.played_opacity * 100.0, 0.0, 100.0, "%", cx),
            theme,
        ));
        color_rows.push(row(
            &t("Unplayed Opacity", "未播放不透明度"),
            "",
            slider_num("opUnplayed", f.unplayed_opacity * 100.0, 0.0, 100.0, "%", cx),
            theme,
        ));
        color_rows.push(row(
            &t("Read-line Colour Override", "修改已读完上一句颜色"),
            &t(
                "Off (default): finished lines keep the played highlight colour. On: non-current finished lines are drawn directly in the chosen colour below (no veil or opacity).",
                "默认关闭：已读完的上一句保持已播放高亮色。开启后，已读完的非当前句直接改用下方所选颜色绘制字形（不再是遮罩/不透明度）。",
            ),
            self.floating_switch("dimRead", f.dim_read_lines, theme, |s, next| s.dim_read_lines = next),
            theme,
        ));
        color_rows.push(hex_row(
            "readPrev",
            t("Finished Line Colour", "已读完上一句颜色"),
            t(
                "When the override above is on, finished lines are drawn in this colour; when off they keep the played highlight colour.",
                "开启上方开关后，已读完的上一句文字字形直接使用此颜色；关闭时仍用已播放高亮色。",
            ),
            &f.read_prev_color,
            cx,
        ));
        if f.shadow {
            color_rows.push(hex_row(
                "shadow",
                t("Shadow Colour", "阴影颜色"),
                t("Photoshop-style shadow colour for the active scheme.", "当前方案的文字阴影颜色。"),
                &f.shadow_color,
            cx));
            color_rows.push(row(
                &t("Shadow Opacity", "阴影不透明度"),
                "",
                slider_num("opShadow", f.shadow_opacity * 100.0, 0.0, 100.0, "%", cx),
                theme,
            ));
        }
        if f.text_stroke {
            color_rows.push(hex_row(
                "stroke",
                t("Text Outline Colour", "文字描边颜色"),
                "#RRGGBB".into(),
                &f.stroke_color,
            cx));
        }
        if f.container_border {
            color_rows.push(hex_row("border", t("Container Border Colour", "容器边框颜色"), "#RRGGBB".into(), &f.border_color, cx));
        }
        color_rows.push(hex_row("bgInteractive", t("Interactive Background Colour", "交互态背景色"), t("Shown while dragging, clicking, hovering or while the toolbar is visible.", "拖动、点击、鼠标悬停或工具条显示时使用的背景色。"), &f.bg_interactive, cx));
        color_rows.push(row(
            &t("Interactive Background Opacity", "交互态背景不透明度"),
            "",
            slider_num("opBgActive", f.bg_interactive_opacity * 100.0, 0.0, 100.0, "%", cx),
            theme,
        ));
        color_rows.push(hex_row("bgIdle", t("Idle Background Colour", "静置态背景色"), t("Idle/static background. Covers only the lyric box: its edge sits flush against the toolbar and it never covers the toolbar or bars. The unlock icon plate reuses this colour and opacity.", "静置态背景色，只覆盖歌词框、紧贴工具条且不覆盖工具条与两条滑块；锁定后工具条正中心解锁键的正方形底色也同步使用这里的颜色和不透明度。"), &f.bg_idle, cx));
        color_rows.push(row(
            &t("Idle Background Opacity", "静置态背景不透明度"),
            "",
            slider_num("opBgIdle", f.bg_idle_opacity * 100.0, 0.0, 100.0, "%", cx),
            theme,
        ));

        // ---- Lyrics calibration (inner subgroup of Display) ----
        let mut calibration_rows: Vec<AnyElement> = Vec::new();
        calibration_rows.push(row(
            &t("Lyrics Calibration", "歌词校准"),
            &t(
                "Milliseconds added to the lyric clock; positive shows lyrics later, negative earlier. The exact-value box sits centered between the −500 ms and +500 ms buttons; type any positive/negative value.",
                "加到歌词时钟上的毫秒偏移：正数让歌词更晚、负数更早。精确输入框（毫秒）居中放在 −500 ms 与 +500 ms 按钮中间，可输入任意正负数。",
            ),
            h_flex()
                .w_full()
                .justify_end()
                .gap(px(6.))
                .items_center()
                .child(self.floating_action("fl-cal-minus", "-500 ms".to_string(), false, |s| s.calibration_ms -= 500, cx))
                .child(num_input("calibration", "ms", 84.0))
                .child(self.floating_action("fl-cal-plus", "+500 ms".to_string(), false, |s| s.calibration_ms += 500, cx))
                .into_any_element(),
            theme,
        ));

        // ---- 翻译 / 注音：同一页面下两个独立的折叠分区 ----
        let mut trans_rows: Vec<AnyElement> = Vec::new();
        let mut pron_rows: Vec<AnyElement> = Vec::new();
        trans_rows.push(row(
            &t("Translation", "歌词翻译"),
            &t("Mounted feature: off makes no requests and starts no worker. Online API / local model wiring and downloads come in the translation phase; for now lyric-file translations show when present.", "挂载型功能：关闭后不发请求、不启动线程。在线 API 与本地模型的接口和下载将在翻译阶段接入；目前开启后会显示歌词文件自带的翻译。"),
            self.floating_switch("translation", f.show_translation, theme, |s, next| s.show_translation = next),
            theme,
        ));
        trans_rows.push(row(
            &t("Translation Mode", "翻译模式"),
            &t("Bilingual keeps the original with the translation under it; Replace shows the translation only.", "对照翻译：原文保留、译文附在下方；完全翻译：只显示译文。"),
            h_flex()
                .gap(px(6.))
                .child(self.floating_action("fl-trans-bilingual", t("Bilingual", "对照翻译"), f.translation_mode == TranslationMode::Bilingual, |s| s.translation_mode = TranslationMode::Bilingual, cx))
                .child(self.floating_action("fl-trans-replace", t("Replace", "完全翻译"), f.translation_mode == TranslationMode::Replace, |s| s.translation_mode = TranslationMode::Replace, cx))
                .into_any_element(),
            theme,
        ));
        if f.show_translation {
            trans_rows.push(row(
                &t("Translation Alignment", "翻译对齐"),
                &t("Vertical layout: align the translation column with the original line's top, centre or bottom.", "竖排时译文列相对原句的对齐方式：对齐原句顶部、居中或底部。"),
                h_flex()
                    .gap(px(6.))
                    .child(self.floating_action("fl-trans-top", t("Top", "顶部"), f.translation_align == TranslationAlign::Top, |s| s.translation_align = TranslationAlign::Top, cx))
                    .child(self.floating_action("fl-trans-center", t("Centre", "居中"), f.translation_align == TranslationAlign::Center, |s| s.translation_align = TranslationAlign::Center, cx))
                    .child(self.floating_action("fl-trans-bottom", t("Bottom", "底部"), f.translation_align == TranslationAlign::Bottom, |s| s.translation_align = TranslationAlign::Bottom, cx))
                    .into_any_element(),
                theme,
            ));
            trans_rows.push(row(
                &t("Translation Follows Original Colours", "翻译颜色跟随原句"),
                &t("On: the translation uses the played / unplayed / read-previous colours of the original line and fills character by character with the line's percentage progress. Off: fixed translation colour.", "开启：译文使用原句的播放色、未播放色、已播放上一句颜色，并按原句进度百分比逐字填充。关闭：使用固定的译文颜色。"),
                self.floating_switch("translation-follow", f.translation_follow_colors, theme, |s, next| s.translation_follow_colors = next),
                theme,
            ));
        }
        trans_rows.push(row(
            &t("Translation Source", "翻译来源"),
            &t("Online OpenAI-compatible API, a user-downloaded local model, or off. Nothing is downloaded automatically.", "在线 OpenAI 兼容接口、用户手动下载的本地模型，或关闭；不会自动下载任何模型。"),
            h_flex()
                .gap(px(4.))
                .child(self.floating_action("fl-src-off", t("Off", "关闭"), f.translation_provider == "off", |s| s.translation_provider = "off".into(), cx))
                .child(self.floating_action("fl-src-api", t("Online API", "在线 API"), f.translation_provider == "api", |s| s.translation_provider = "api".into(), cx))
                .child(self.floating_action("fl-src-local", t("Local Model", "本地模型"), f.translation_provider == "local", |s| s.translation_provider = "local".into(), cx))
                .into_any_element(),
            theme,
        ));
        pron_rows.push(row(
            &t("Pronunciation", "注音"),
            &t("Mounted feature: off loads no dictionary and uses no CPU. When enabled it picks pinyin for Chinese, romaji for Japanese and IPA for English from local dictionaries or an online API.", "挂载型功能：关闭后不加载词典、不占用 CPU。开启后按语言自动选择：中文拼音、日文罗马音、英文音标；来源为本地词典或在线 API。"),
            self.floating_switch("pronunciation", f.show_pronunciation, theme, |s, next| s.show_pronunciation = next),
            theme,
        ));
        pron_rows.push(row(
            &t("Pronunciation Layout", "注音布局"),
            &t("Whole-line annotation above the lyric, or ruby text attached to each word/character.", "整行注音显示在歌词上方，或逐词/逐字 ruby 注音贴在每个字词旁。"),
            h_flex()
                .gap(px(6.))
                .child(self.floating_action("fl-pron-line", t("Whole Line", "整行"), f.pronunciation_layout == PronunciationLayout::WholeLine, |s| s.pronunciation_layout = PronunciationLayout::WholeLine, cx))
                .child(self.floating_action("fl-pron-ruby", t("Ruby", "逐字"), f.pronunciation_layout == PronunciationLayout::Ruby, |s| s.pronunciation_layout = PronunciationLayout::Ruby, cx))
                .into_any_element(),
            theme,
        ));
        pron_rows.push(row(
            &t("Pronunciation Source", "注音来源"),
            &t("Local dictionary (user-downloaded) or online phonetic API; dictionaries are never downloaded automatically.", "本地词库（用户手动下载）或在线注音 API；默认不下载任何词典。"),
            h_flex()
                .gap(px(4.))
                .child(self.floating_action("fl-pron-off", t("Off", "关闭"), f.pronunciation_provider == "off", |s| s.pronunciation_provider = "off".into(), cx))
                .child(self.floating_action("fl-pron-dict", t("Local Dict", "本地词库"), f.pronunciation_provider == "dict", |s| s.pronunciation_provider = "dict".into(), cx))
                .child(self.floating_action("fl-pron-api", t("Online API", "在线 API"), f.pronunciation_provider == "api", |s| s.pronunciation_provider = "api".into(), cx))
                .into_any_element(),
            theme,
        ));

        // ---- 舞台 / 性能 / 扩展：三个独立的顶层分区 ----
        let mut stage_rows: Vec<AnyElement> = Vec::new();
        let mut perf_rows: Vec<AnyElement> = Vec::new();
        let stage_ready = crate::style_pack::component_available("stage-folia");
        let stage_enabled = crate::style_pack::is_enabled("stage-folia");
        let stage_has_local = crate::style_pack::has_local("stage-folia");
        let stage_can_heavy = stage_ready && stage_enabled;
        let stage_busy_now = self.app.read(cx).pack_busy.as_deref() == Some("stage-folia");
        let stage_status = self.app.read(cx).pack_status.clone();
        let stage_desc = if stage_can_heavy {
            t("Only applies to the Now Playing → Stage page. Off uses the built-in lightweight native stage. On uses the downloaded, unmodified Folia renderer in WebView2 covering the light stage; leaving the stage, minimizing or closing playback unmounts it completely.", "仅作用于播放页的“舞台”子页。关闭时使用内置轻型原生舞台；开启后由已下载的原版 Folia 渲染器通过 WebView2 覆盖并停止轻型舞台；离开舞台页、最小化或关闭播放页都会彻底卸载。")
        } else {
            t("Install and enable the component first. Until then the built-in lightweight native stage is used and this switch cannot turn on.", "请先安装并启用组件；在此之前使用内置轻型原生舞台，该开关不会开启。")
        };
        stage_rows.push(row(
            &t("Heavy Folia Stage", "重型 Folia 舞台"),
            &stage_desc,
            self.floating_switch("heavy-stage", f.heavy_stage && stage_can_heavy, theme, move |s, next| {
                if !next || stage_can_heavy {
                    s.heavy_stage = next;
                }
            }),
            theme,
        ));
        let mut comp_buttons: Vec<AnyElement> = Vec::new();
        if stage_ready {
            {
                let app = self.app.clone();
                let label = if stage_enabled { t("Disable", "停用") } else { t("Enable", "启用") };
                let next = !stage_enabled;
                comp_buttons.push(Button::new("stage-folia-toggle").label(SharedString::from(label)).on_click(cx.listener(move |_, _, _, cx| {
                    let _ = app.update(cx, |view, cx| view.pack_set_enabled("stage-folia", next, cx));
                    cx.notify();
                })).into_any_element());
            }
            {
                let app = self.app.clone();
                comp_buttons.push(Button::new("stage-folia-remove").label(t("Uninstall", "卸载")).on_click(cx.listener(move |_, _, _, cx| {
                    let _ = app.update(cx, |view, cx| view.pack_remove("stage-folia", cx));
                    cx.notify();
                })).into_any_element());
            }
        } else {
            {
                let app = self.app.clone();
                comp_buttons.push(Button::new("stage-folia-download").label(if stage_busy_now {
                    t("Installing…", "正在安装…")
                } else {
                    t("Download Component", "下载组件")
                }).disabled(stage_busy_now).on_click(cx.listener(move |_, _, _, cx| {
                    let _ = app.update(cx, |view, cx| view.pack_download("stage-folia", cx));
                    cx.notify();
                })).into_any_element());
            }
        }
        let status_line = if stage_busy_now {
            t("Downloading / installing Folia stage component…", "正在下载 / 安装 Folia 舞台组件…")
        } else if !stage_ready {
            if stage_has_local {
                t("Not installed · local component package found (click Download Component to install offline)", "未安装 · 检测到本地组件包（点击“下载组件”即可离线安装）")
            } else {
                t("Not installed (never downloaded automatically)", "未安装（默认不会自动下载）")
            }
        } else if stage_enabled {
            t("Installed · Enabled (WebView2 component ready)", "已安装 · 已启用（WebView2 组件就绪）")
        } else {
            t("Installed · Disabled", "已安装 · 已停用")
        };
        let mut comp_control: Vec<AnyElement> = vec![
            div().text_size(px(12.5)).text_color(theme.muted_foreground).child(status_line).into_any_element(),
            h_flex().flex_wrap().gap(px(6.)).items_center().children(comp_buttons).into_any_element(),
        ];
        if !stage_status.is_empty() { comp_control.push(div().text_size(px(11.5)).text_color(theme.muted_foreground).child(stage_status).into_any_element()); }
        stage_rows.push(row(
            &t("Folia Stage Component", "Folia 舞台组件"),
            &t("Optional WebView2 runtime with the original unmodified Folia renderer. Never installed automatically: click Download Component (or install the bundled local package) to install it, then enable the heavy stage. Disabling or uninstalling unmounts every host process and the local stream service.", "可选 WebView2 运行时，内置原封不动、未改样式代码的 Folia 渲染器。默认不自动安装：点击“下载组件”（或安装随附本地组件包）后启用重型舞台；停用或卸载会彻底卸载宿主进程和本地数据流服务。"),
            v_flex().gap(px(6.)).items_start().children(comp_control).into_any_element(),
            theme,
        ));
        stage_rows.push(row(
            &t("Prewarm Heavy Stage", "提前预热重型舞台"),
            &t("Start Folia in the background while the window is open (even on the main page), parked behind the main window with rendering paused. Entering the stage then shows an already-composited frame without a flash. Off starts Folia only when the Stage page opens.", "窗口打开期间（包括主界面）就在后台启动 Folia，停靠在主窗口后方并暂停渲染；真正进入舞台时直接显示已合成的画面，不再闪白。关闭后仅当打开舞台页时才启动。"),
            self.floating_switch("heavy-prewarm", f.heavy_stage_prewarm, theme, move |s, next| {
                s.heavy_stage_prewarm = next;
            }),
            theme,
        ));
        if f.heavy_stage {
            let builtin_lyrics = [
                ("classic", "Classic · Luminous", "经典 · 流光"), ("sonnet", "Sonnet", "商籁"), ("tune", "Tune", "律动"),
                ("still", "Still", "静帧"), ("tempera", "Tempera", "蛋彩"), ("tilt", "Tilt", "倾斜"), ("partita", "Partita", "云阶"),
                ("fume", "Fume", "烟雾"), ("claddagh", "Claddagh", "克拉达"), ("monet", "Monet", "莫奈"), ("pendolo", "Pendolo", "钟摆"),
                ("cappella", "Cappella", "卡佩拉"), ("diorama", "Diorama", "镜台"), ("cadenza", "Cadenza", "华彩"), ("lumiere", "Lumière", "绘光"),
                ("hanabi", "Hanabi", "花火"), ("machi", "Machi", "町景"), ("metaphor", "Metaphor", "隐喻"), ("nebbia", "Nebbia", "雾笺"),
            ];
            let mut lyric_styles: Vec<(String, String, String)> = builtin_lyrics
                .iter()
                .map(|(id, en, zh)| (id.to_string(), en.to_string(), zh.to_string()))
                .collect();
            for m in crate::folia_mods::style_modes() {
                lyric_styles.push((m.mode_id, m.label_en, m.label_zh));
            }
            let current = lyric_styles.iter().find(|(id, _, _)| id == &f.heavy_stage_lyrics_style && crate::settings::heavy_style_on(&f, id)).map(|(_, en, zl)| if zh { zl.clone() } else { en.clone() }).unwrap_or_else(|| {
                let fb = crate::settings::heavy_first_style(&f);
                lyric_styles.iter().find(|(id, _, _)| id == &fb).map(|(_, en, zl)| if zh { zl.clone() } else { en.clone() }).unwrap_or_else(|| t("Classic · Luminous", "经典 · 流光"))
            });
            let app = self.app.clone();
            let active_lyric = f.heavy_stage_lyrics_style.clone();
            let style_on = f.heavy_style_enabled.clone();
            let lyric_styles = lyric_styles.clone();
            let menu = move |mut menu: gpui_kit::component::menu::PopupMenu, _: &mut Window, _: &mut Context<gpui_kit::component::menu::PopupMenu>| {
                for (id, en, zl) in &lyric_styles {
                    if !style_on.get(id).copied().unwrap_or(true) { continue; }
                    let app = app.clone();
                    let id = id.clone();
                    let en = en.clone();
                    let zh_label = zl.clone();
                    menu = menu.item(gpui_kit::component::menu::PopupMenuItem::new(if zh { zh_label.clone() } else { en.clone() }).checked(id == active_lyric).on_click(move |_, _, cx| {
                        let id = id.clone();
                        let _ = app.update(cx, |view, cx| { view.update_floating(cx, |s| s.heavy_stage_lyrics_style = id); });
                    }));
                }
                menu
            };
            let dropdown = Button::new("fl-hvlyrics-dd").label(SharedString::from(current)).icon(Icon::new(IconName::ChevronDown).size(px(12.))).ghost().dropdown_menu_with_anchor(gpui_kit::Anchor::BottomLeft, menu).into_any_element();
            stage_rows.push(row(
                &t("Folia Lyric Performance Style", "Folia 歌词演出样式"),
                &t("All 19 Folia built-in styles (exactly the Folia modes); can also be switched inside the stage HUD.", "完整 19 个 Folia 内置演出样式；也可在舞台内调节面板切换。"),
                dropdown,
                theme,
            ));
            stage_rows.push(row(
                &t("Folia Background Mode", "Folia 背景模式"),
                &t("Original Folia backgrounds: Common, Latent, Monet, Nomand, Sora, URL image.", "原版 Folia 内置背景：Common、Latent、Monet、Nomand、Sora、URL 图片。"),
                {
                    let mut btns: Vec<AnyElement> = Vec::new();
                    for (id, en, zh) in [("latent", "Latent", "隐现"), ("common", "Common", "通用"), ("monet", "Monet", "莫奈"), ("nomand", "Nomand", "漫游"), ("sora", "Sora", "空"), ("url", "URL Image", "自定义图片")] {
                        btns.push(self.floating_action(SharedString::from(format!("fl-hvstyle-{id}")), t(en, zh), f.heavy_stage_style == id, move |s| s.heavy_stage_style = id.to_string(), cx));
                    }
                    h_flex().flex_wrap().gap(px(6.)).items_center().children(btns).into_any_element()
                },
                theme,
            ));
            let anim = f.heavy_stage_animation.as_str();
            let mut anim_btns: Vec<AnyElement> = Vec::new();
            for (id, en, zh) in [("calm", "Calm", "平静"), ("normal", "Normal", "标准"), ("chaotic", "Active", "活跃")] {
                anim_btns.push(self.floating_action(SharedString::from(format!("fl-hvanim-{id}")), t(en, zh), anim == id, move |s| s.heavy_stage_animation = id.to_string(), cx));
            }
            stage_rows.push(row(
                &t("Folia Animation Intensity", "Folia 动画强度"),
                &t("Maps to Folia's built-in calm / normal / active theme levels; shared with the in-stage Tune panel.", "对应原版 Folia 主题内置的平静 / 标准 / 活跃三档；与舞台内“调节”面板同步。"),
                h_flex().flex_wrap().gap(px(6.)).items_center().children(anim_btns).into_any_element(),
                theme,
            ));
            stage_rows.push(row(
                &t("Folia Lyric Scale", "Folia 歌词大小"),
                &t("Overall lyric scale 0.6–1.8×; shared with the in-stage Tune panel.", "舞台歌词整体缩放 0.6–1.8×；与舞台内“调节”面板同步。"),
                h_flex().gap(px(6.)).items_center()
                    .child(num_input("heavyScale", "x", 76.0))
                    .into_any_element(),
                theme,
            ));
            stage_rows.push(row(
                &t("Folia Font", "Folia 字体"),
                &t("Choose any font installed in Windows for the Folia stage lyrics and subtitles.", "可为 Folia 舞台歌词与字幕选择任意一款系统已安装字体。"),
                self.font_family_control("heavy", f.heavy_stage_font.clone(), lang, theme, cx),
                theme,
            ));
            stage_rows.push(row(
                &t("Translation Under Lyrics", "歌词下方翻译"),
                &t("Show Folia's translation line using the original Folia subtitle system and Hongchen Zhiyin's lyric translation data / translation settings.", "使用原版 Folia 字幕系统显示翻译行，译文内容来自红尘之音现有的歌词翻译数据与翻译设置。"),
                self.floating_switch("heavy-translation", f.heavy_stage_translation, theme, |s, next| s.heavy_stage_translation = next),
                theme,
            ));
            // ---- Folia subtitle / overlay details (reusing Jiyin controls) ----
            stage_rows.push(row(
                &t("Subtitle Scale", "字幕缩放"),
                &t("Scale of Folia's secondary subtitle line under the performance, 0.5–2.0×.", "Folia 演出下方的副字幕行缩放，0.5–2.0×。"),
                num_input("heavySubtitleScale", "x", 84.0),
                theme,
            ));
            stage_rows.push(row(
                &t("Visualizer Opacity", "画面不透明度"),
                &t("Opacity of the whole Folia visualizer layer, 10–100%.", "整个 Folia 画面层的不透明度，10–100%。"),
                num_input("heavyVisualOp", "%", 84.0),
                theme,
            ));
            stage_rows.push(row(
                &t("Subtitle Plate", "字幕底板"),
                &t("Draw a readable plate behind the bottom subtitle and set its opacity.", "在底部字幕后方绘制可读性底板，并可设置其不透明度。"),
                h_flex().gap(px(8.)).items_center()
                    .child(self.floating_switch("heavy-overlay-bg", f.heavy_stage_overlay_bg, theme, |s, next| s.heavy_stage_overlay_bg = next))
                    .child(num_input("heavyOverlayOp", "%", 84.0))
                    .into_any_element(),
                theme,
            ));
            stage_rows.push(row(
                &t("Upcoming Lyrics Blur", "模糊未唱歌词"),
                &t("Blur the next lines for a depth-of-field look; off keeps them crisp and cheaper to draw.", "模糊后续未唱行以形成景深；关闭更清晰也更省绘制。"),
                self.floating_switch("heavy-upcoming", f.heavy_stage_upcoming_blur, theme, |s, next| s.heavy_stage_upcoming_blur = next),
                theme,
            ));
            stage_rows.push(row(
                &t("Harmony Subtitles", "和声字幕"),
                &t("Show background-vocal / harmony lines when the lyrics carry them.", "歌词含背景和声时显示和声字幕。"),
                self.floating_switch("heavy-harmony", f.heavy_stage_harmony, theme, |s, next| s.heavy_stage_harmony = next),
                theme,
            ));
            stage_rows.push(row(
                &t("Static Mode (Low Power)", "静态模式（低功耗）"),
                &t("Freeze Folia motion for an almost still, very low GPU stage; clock and lyric highlight still advance.", "冻结 Folia 动效，仅保留进度与歌词高亮，显著降低 GPU 占用。"),
                self.floating_switch("heavy-static", f.heavy_stage_static, theme, |s, next| s.heavy_stage_static = next),
                theme,
            ));
            // ---- Background details ----
            stage_rows.push(row(
                &t("Ghost Cover Colour Tint", "背景封面着色"),
                &t("Use the cover's dominant colour to tint the background (Folia useCoverColorBg).", "使用封面主色为背景着色（Folia useCoverColorBg）。"),
                self.floating_switch("heavy-cover-color", f.heavy_stage_cover_color, theme, |s, next| s.heavy_stage_cover_color = next),
                theme,
            ));
            stage_rows.push(row(
                &t("Background Opacity", "背景不透明度"),
                &t("Background layer opacity, 0–100% (Folia background.opacity).", "背景层不透明度，0–100%（Folia background.opacity）。"),
                num_input("heavyBgOp", "%", 84.0),
                theme,
            ));
            stage_rows.push(row(
                &t("Corner Vignette", "四角暗角"),
                &t("Darken the four corners / edges of the stage (Folia vignette). Turn off to keep the stage flat and bright.", "压暗舞台四角与边缘（Folia 暗角）。关闭可保持舞台平亮。"),
                self.floating_switch("heavy-bg-vignette", f.heavy_stage_bg_vignette, theme, |s, next| s.heavy_stage_bg_vignette = next),
                theme,
            ));
            stage_rows.push(row(
                &t("Geometric Background", "几何背景"),
                &t("Draw Folia's geometric shapes behind the lyrics in Common mode.", "通用模式下在歌词后方绘制 Folia 几何图形。"),
                self.floating_switch("heavy-bg-geo", f.heavy_stage_bg_geometry, theme, |s, next| s.heavy_stage_bg_geometry = next),
                theme,
            ));
            if matches!(f.heavy_stage_style.as_str(), "monet" | "nomand") {
                let bg_custom = f.heavy_stage_bg_custom.trim().to_string();
                let bg_file = std::path::Path::new(&bg_custom).file_name().and_then(|s| s.to_str()).unwrap_or("").to_string();
                stage_rows.push(row(
                    &t("Background Image Source", "漫游背景图片来源"),
                    &t("Cover: derive the background from the song cover. Custom: use your own picture (upload below / clear).", "封面：从歌曲封面生成背景。自定义：使用自己的图片（在下方上传 / 清空）。"),
                    h_flex().gap(px(6.)).items_center()
                        .child(self.floating_action("heavy-bg-src-cover", t("Cover", "封面"), f.heavy_stage_bg_source != "custom", |s| s.heavy_stage_bg_source = "cover".into(), cx))
                        .child(self.floating_action("heavy-bg-src-custom", t("Custom Image", "自定义图片"), f.heavy_stage_bg_source == "custom", |s| s.heavy_stage_bg_source = "custom".into(), cx))
                        .into_any_element(),
                    theme,
                ));
                let pick_title = t("Choose Background Image", "选择背景图片").to_string();
                let upload = self.floating_action("heavy-bg-upload", t("Upload Background", "上传背景图"), false, move |s| {
                    if let Some(path) = jiyin_platform::pick_file(&pick_title, "Images (*.png;*.jpg;*.jpeg;*.webp;*.gif;*.bmp)", &["png", "jpg", "jpeg", "webp", "gif", "bmp"]) {
                        s.heavy_stage_bg_custom = path;
                        s.heavy_stage_bg_source = "custom".into();
                    }
                }, cx);
                let clear = self.floating_action("heavy-bg-clear", t("Clear Background", "清空背景图"), false, |s| {
                    s.heavy_stage_bg_custom.clear();
                    s.heavy_stage_bg_source = "cover".into();
                }, cx);
                let current_file = if bg_file.is_empty() { t("none", "无") } else { bg_file.clone() };
                let detail = format!(
                    "{}{}",
                    t("Served locally to Folia's WebView2 (no network upload). Current file: ", "由本地服务直接提供给 Folia 的 WebView2（不上传网络）。当前文件："),
                    current_file
                );
                stage_rows.push(row(
                    &t("Custom Background Picture", "自定义背景图"),
                    &detail,
                    h_flex().gap(px(6.)).items_center().child(upload).child(clear).into_any_element(),
                    theme,
                ));
            }
            if f.heavy_stage_style == "monet" {
                stage_rows.push(row(
                    &t("Monet Blur", "莫奈模糊"),
                    &t("Monet background blur radius in pixels, 0–60 (Folia default 6).", "莫奈背景模糊半径（像素），0–60（Folia 默认 6）。"),
                    num_input("heavyMonetBlur", "px", 84.0),
                    theme,
                ));
                stage_rows.push(row(
                    &t("Monet Wash Opacity", "莫奈叠色不透明度"),
                    &t("Opacity of Monet's darkening colour wash, 0–100% (Folia default 74%).", "莫奈压暗叠色的不透明度，0–100%（Folia 默认 74%）。"),
                    num_input("heavyMonetOverlay", "%", 84.0),
                    theme,
                ));
                stage_rows.push(row(
                    &t("Monet Motion & Streaks", "莫奈漂移与光纹"),
                    &t("Slow background drift and light streaks; turn both off for the cheapest Monet stage.", "缓慢背景漂移与光纹；同时关闭最省性能。"),
                    h_flex().gap(px(8.)).items_center()
                        .child(self.floating_switch("heavy-monet-drift", f.heavy_stage_monet_drift, theme, |s, next| s.heavy_stage_monet_drift = next))
                        .child(self.floating_switch("heavy-monet-streaks", f.heavy_stage_monet_streaks, theme, |s, next| s.heavy_stage_monet_streaks = next))
                        .into_any_element(),
                    theme,
                ));
            }
            if f.heavy_stage_style == "nomand" {
                stage_rows.push(row(
                    &t("Nomand Effect", "漫游背景效果"),
                    &t("Original Folia Nomand effects: Dithering, Fluted Glass, Paper Texture, Halftone Dots, Lens Distortion, ASCII.", "原版 Folia 漫游效果：抖动、长虹玻璃、纸张纹理、半调网点、镜头畸变、ASCII。"),
                    {
                        let mut btns: Vec<AnyElement> = Vec::new();
                        for (id, en, zh) in [("dithering", "Dithering", "抖动"), ("fluted-glass", "Fluted Glass", "长虹玻璃"), ("paper-texture", "Paper Texture", "纸张纹理"), ("halftone-dots", "Halftone Dots", "半调网点"), ("lens-distortion", "Lens Distortion", "镜头畸变"), ("ascii", "ASCII", "ASCII")] {
                            btns.push(self.floating_action(SharedString::from(format!("fl-hvnomand-{id}")), t(en, zh), f.heavy_stage_nomand_effect == id, move |s| s.heavy_stage_nomand_effect = id.to_string(), cx));
                        }
                        h_flex().flex_wrap().gap(px(6.)).items_center().children(btns).into_any_element()
                    },
                    theme,
                ));
                if f.heavy_stage_nomand_effect == "dithering" {
                    stage_rows.push(row(
                        &t("Dithering Matrix", "抖动矩阵"),
                        &t("Dithering pattern size: 2×2, 4×4 or 8×8.", "抖动图案尺寸：2×2、4×4 或 8×8。"),
                        h_flex().gap(px(6.)).items_center()
                            .child(self.floating_action("fl-hvnomand-d2", "2×2".into(), f.heavy_stage_nomand_dither == "2x2", |s| s.heavy_stage_nomand_dither = "2x2".into(), cx))
                            .child(self.floating_action("fl-hvnomand-d4", "4×4".into(), f.heavy_stage_nomand_dither == "4x4", |s| s.heavy_stage_nomand_dither = "4x4".into(), cx))
                            .child(self.floating_action("fl-hvnomand-d8", "8×8".into(), f.heavy_stage_nomand_dither == "8x8", |s| s.heavy_stage_nomand_dither = "8x8".into(), cx))
                            .into_any_element(),
                        theme,
                    ));
                }
                stage_rows.push(row(
                    &t("Readability Overlay", "可读性叠色"),
                    &t("Darken/veil the photo background behind the lyrics (Folia Nomand overlay).", "在歌词后的背景图上叠加可读性遮罩（Folia Nomand overlay）。"),
                    self.floating_switch("heavy-nomand-overlay", f.heavy_stage_nomand_overlay, theme, |s, next| s.heavy_stage_nomand_overlay = next),
                    theme,
                ));
                stage_rows.push(row(
                    &t("Overlay Opacity", "叠色透明度"),
                    &t("Opacity of the readability overlay, 0–100% (Folia default 35%).", "可读性叠色的透明度，0–100%（Folia 默认 35%）。"),
                    num_input("heavyNomandOverlayOp", "%", 84.0),
                    theme,
                ));
            }
            if f.heavy_stage_style == "latent" {
                stage_rows.push(row(
                    &t("Latent Display Mode", "隐现显示模式"),
                    &t("Dithering, Mesh or Both.", "抖动、网格或两者同时。"),
                    h_flex().gap(px(6.)).items_center()
                        .child(self.floating_action("fl-hvlatent-d", t("Dithering", "抖动"), f.heavy_stage_latent_mode == "dithering", |s| s.heavy_stage_latent_mode = "dithering".into(), cx))
                        .child(self.floating_action("fl-hvlatent-m", t("Mesh", "网格"), f.heavy_stage_latent_mode == "mesh", |s| s.heavy_stage_latent_mode = "mesh".into(), cx))
                        .child(self.floating_action("fl-hvlatent-b", t("Both", "两者"), f.heavy_stage_latent_mode == "both", |s| s.heavy_stage_latent_mode = "both".into(), cx))
                        .into_any_element(),
                    theme,
                ));
                stage_rows.push(row(
                    &t("Latent Readability Overlay", "隐现可读性叠色"),
                    &t("Overlay on/off and its opacity 0–100% (Folia default 35%).", "可读性叠色开关与透明度 0–100%（Folia 默认 35%）。"),
                    h_flex().gap(px(8.)).items_center()
                        .child(self.floating_switch("heavy-latent-overlay", f.heavy_stage_latent_overlay, theme, |s, next| s.heavy_stage_latent_overlay = next))
                        .child(num_input("heavyLatentOverlayOp", "%", 84.0))
                        .into_any_element(),
                    theme,
                ));
            }
        }

        perf_rows.push(row(
            &t("Overlay Frame Rate Cap", "悬浮窗帧率上限"),
            &t("Caps redraws per second (15–60); when paused or static the overlay does not repaint at all. Pick a preset or type any value in Custom.", "限制每秒重绘次数（15–60）；暂停或画面静止时悬浮窗不会重绘。可选预设，也可在最后的“自定义”里输入任意值。"),
            preset_custom(
                "fps",
                &[(15., "15"), (24., "24"), (30., "30"), (60., "60")],
                f.fps as f32,
                0.5,
                |s, v| s.fps = v.round().clamp(15.0, 60.0) as u32,
                |v| format!("{} fps", v.round() as u32),
                "fps",
                70.0,
                cx,
            ),
            theme,
        ));
        if stage_can_heavy && f.heavy_stage {
        perf_rows.push(row(
            &t("Heavy Stage Render Resolution", "重型舞台渲染分辨率"),
            &t("Folia lyric canvas render scale, 50–200% (100% = native). 50–75% saves GPU fill-rate and memory with slightly softer glyphs; changes reload the WebView2 page once and apply immediately.", "Folia 歌词画布渲染分辨率，50–200%（100% = 原始）。50–75% 可明显降低 GPU 填充率与显存占用，字形略柔；修改后舞台会自动重载一次并立即生效。可选预设，也可在最后的“自定义”里输入 50–200 的任意百分比。"),
            preset_custom(
                "heavyRenderScale",
                &[(50., "50%"), (75., "75%"), (100., "100%"), (150., "150%"), (200., "200%")],
                f.heavy_stage_render_scale * 100.0,
                0.01,
                |s, v| s.heavy_stage_render_scale = (v / 100.0).clamp(0.5, 2.0),
                |v| format!("{}%", fmt_num(v)),
                "%",
                66.0,
                cx,
            ),
            theme,
        ));
        perf_rows.push(row(
            &t("Heavy Stage Antialiasing", "重型舞台抗锯齿"),
            &t("Folia lyric antialiasing: Auto follows the renderer, On forces smoothing, Off is fastest. Changes reload the WebView2 page once.", "Folia 歌词抗锯齿：自动跟随渲染器，开启强制平滑，关闭最省性能。修改后会自动重载一次舞台页面。"),
            h_flex()
                .gap(px(6.))
                .items_center()
                .child(self.floating_action("fl-hvaa-auto", t("Auto", "自动"), f.heavy_stage_antialias == "auto", |s| s.heavy_stage_antialias = "auto".into(), cx))
                .child(self.floating_action("fl-hvaa-on", t("On", "开启"), f.heavy_stage_antialias == "on", |s| s.heavy_stage_antialias = "on".into(), cx))
                .child(self.floating_action("fl-hvaa-off", t("Off", "关闭"), f.heavy_stage_antialias == "off", |s| s.heavy_stage_antialias = "off".into(), cx))
                .into_any_element(),
            theme,
        ));
        perf_rows.push(row(
            &t("Heavy Stage Frame Rate", "重型舞台帧率"),
            &t("Caps Folia's requestAnimationFrame loop from 10 to 60 FPS (24/30 recommended; 45/60 for extra smoothness). Applied live without reloading.", "限制 Folia 的 requestAnimationFrame 循环为 10–60 FPS（推荐 24/30；需要更顺滑可选 45/60），实时生效无需重载。可选预设，也可在最后的“自定义”里输入 10–60 的任意整数。"),
            preset_custom(
                "heavyFps",
                &[(24., "24"), (30., "30"), (45., "45"), (60., "60")],
                f.heavy_stage_fps as f32,
                0.5,
                |s, v| s.heavy_stage_fps = v.round().clamp(10.0, 60.0) as u32,
                |v| format!("{} fps", v.round() as u32),
                "fps",
                70.0,
                cx,
            ),
            theme,
        ));
                }
        perf_rows.push(row(
            &t("Component & Effects Cache Budget", "组件与特效缓存上限"),
            &t("Disk budget for downloaded effects, models and dictionaries (MB, 16–16384)", "特效、模型与词典的磁盘上限（MB，16–16384）"),
            num_input("cacheMb", "MB", 96.0),
            theme,
        ));

        // Inner subgroups folded into their top-level sections.
        display_rows.insert(
            1,
            floating_subsection(
                "windowBar",
                t("Window, Toolbar & Lock", "窗口、工具条与锁定"),
                window_rows,
                self.floating_collapsed.contains("windowBar"),
                theme,
                cx,
            ),
        );
        align_rows.push(floating_subsection(
            "calibration",
            t("Lyrics Calibration", "歌词校准"),
            calibration_rows,
            self.floating_collapsed.contains("calibration"),
            theme,
            cx,
        ));
        display_rows.push(floating_subsection(
            "spacing",
            t("Unified Spacing", "统一间距"),
            spacing_rows,
            self.floating_collapsed.contains("spacing"),
            theme,
            cx,
        ));
        color_rows.push(floating_subsection(
            "colorflow",
            t("Colour Flow / Gradient Parameters (shared)", "彩色流转 / 彩色渐变参数（进度条、音量条、律动条共用）"),
            colorflow_rows,
            self.floating_collapsed.contains("colorflow"),
            theme,
            cx,
        ));
        let mut page = v_flex().w_full().gap(px(14.));
        if kind == PageKind::Floating {
            // R4-1: in-page segmented tabs replace the former second-level
            // folding between Floating and Translation & Pronunciation.
            let tab_labels: [(&'static str, &'static str); 4] = [
                ("Display & Behaviour", "显示与行为"),
                ("Colours & Backgrounds", "颜色与背景"),
                ("Translation & Pronunciation", "翻译与注音"),
                ("Calibration & Alignment", "校准与对齐"),
            ];
            let active_tab = (self.fl_tab.clamp(0, 3)) as usize;
            let mut tabs = h_flex().w_full().gap(px(6.)).flex_wrap();
            for (i, (en, zh)) in tab_labels.iter().enumerate() {
                let selected = active_tab == i;
                tabs = tabs.child(
                    Button::new(SharedString::from(format!("fl-tab-{i}")))
                        .label(t(*en, *zh))
                        .when(selected, |b| b.primary())
                        .when(!selected, |b| b.ghost())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fl_tab = i as u8;
                            cx.notify();
                        }))
                        .into_any_element(),
                );
            }
            let body: Vec<AnyElement> = match active_tab {
                0 => vec![
                    floating_plain(display_rows, theme),
                    floating_section("type", t("Typography", "文字样式"), type_rows, self.floating_collapsed.contains("type"), theme, cx),
                    floating_section("bars", t("Progress & Volume Bars", "进度与音量条"), bar_rows, self.floating_collapsed.contains("bars"), theme, cx),
                    floating_section("rhythm", t("Rhythm Visualiser", "独立律动条"), rhythm_rows, self.floating_collapsed.contains("rhythm"), theme, cx),
                ],
                1 => vec![floating_plain(color_rows, theme)],
                2 => vec![
                    floating_section("trans", t("Translation", "翻译"), trans_rows, self.floating_collapsed.contains("trans"), theme, cx),
                    floating_section("pron", t("Pronunciation", "注音"), pron_rows, self.floating_collapsed.contains("pron"), theme, cx),
                ],
                _ => vec![floating_plain(align_rows, theme)],
            };
            page = page.child(tabs).children(body);
        } else if kind == PageKind::Stage {
            // 舞台分区只跟随插件管理里的舞台扩展：组件未安装或停用时整项消失。
            page = page
                .when(stage_can_heavy, |p| p.child(floating_section("stage", t("Stage", "舞台"), stage_rows, self.floating_collapsed.contains("stage"), theme, cx)))
                .child(floating_section("perf", t("Performance", "性能"), perf_rows, self.floating_collapsed.contains("perf"), theme, cx));
        }
        page.into_any_element()
    }
}
