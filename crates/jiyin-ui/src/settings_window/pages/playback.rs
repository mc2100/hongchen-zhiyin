use super::*;

impl SettingsWindow {
    /// Commits a Playback background field; invalid values bounce back.
    pub(in crate::settings_window) fn commit_pb_value(
        &mut self,
        key: &'static str,
        input: &Entity<InputState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let raw = input.read(cx).value().to_string();
        let app = self.app.clone();
        let parsed = parse_float_field(&raw);
        let _ = app.update(cx, |view, cx| {
            match key {
                "pbBlur" => {
                    if let Some(v) = parsed {
                        view.settings.playback_bg_blur = v.clamp(0.0, 100.0);
                    }
                }
                "pbVigStrength" => {
                    if let Some(v) = parsed {
                        view.settings.playback_bg_vignette_strength = v.clamp(0.0, 100.0);
                    }
                }
                "pbVigRange" => {
                    if let Some(v) = parsed {
                        view.settings.playback_bg_vignette_range = v.clamp(0.0, 100.0);
                    }
                }
                "pbClarity" => {
                    if let Some(v) = parsed {
                        view.settings.playback_bg_clarity = v.round().clamp(1.0, 100.0) as u32;
                    }
                }
                "pbCoverOp" => {
                    if let Some(v) = parsed {
                        view.settings.playback_bg_cover_opacity = (v / 100.0).clamp(0.0, 1.0);
                    }
                }
                "pbOverlayOp" => {
                    if let Some(v) = parsed {
                        view.settings.playback_bg_overlay_opacity = (v / 100.0).clamp(0.0, 1.0);
                    }
                }
                "pbSpeed" => {
                    if let Some(v) = parsed {
                        view.settings.playback_bg_motion_speed = v.clamp(0.1, 3.0);
                    }
                }
                "pbStrength" => {
                    if let Some(v) = parsed {
                        view.settings.playback_bg_random_strength = v.clamp(0.0, 2.5);
                    }
                }
                "pbHue" => {
                    if let Some(v) = parsed {
                        view.settings.playback_bg_hue_offset = v.clamp(-180.0, 180.0);
                    }
                }
                "pbSat" => {
                    if let Some(v) = parsed {
                        view.settings.playback_bg_sat_offset = v.clamp(-100.0, 100.0);
                    }
                }
                "pbLight" => {
                    if let Some(v) = parsed {
                        view.settings.playback_bg_light_offset = v.clamp(-100.0, 100.0);
                    }
                }
                "pbCustomColor" => {
                    if let Some(hex) = normalize_hex_color(&raw) {
                        view.settings.playback_bg_custom_color = hex;
                    }
                }
                "pbCustomImage" => {
                    view.settings.playback_bg_custom_image = raw.trim().to_string();
                }
                "pbPackSource" => {
                    view.settings.style_pack_source = raw.trim().to_string();
                    view.load_beautify(cx);
                }
                "pbPluginStorage" => {
                    view.set_plugin_storage_dir(&raw, cx);
                }
                _ => {}
            }
            view.settings.save();
            cx.notify();
        });
        let shown = match key {
            "pbBlur" => fmt_num(app.read(cx).settings.playback_bg_blur),
            "pbClarity" => fmt_num(app.read(cx).settings.playback_bg_clarity as f32),
            "pbVigStrength" => fmt_num(app.read(cx).settings.playback_bg_vignette_strength),
            "pbVigRange" => fmt_num(app.read(cx).settings.playback_bg_vignette_range),
            "pbCoverOp" => fmt_num(app.read(cx).settings.playback_bg_cover_opacity * 100.0),
            "pbOverlayOp" => fmt_num(app.read(cx).settings.playback_bg_overlay_opacity * 100.0),
            "pbSpeed" => fmt_num(app.read(cx).settings.playback_bg_motion_speed),
            "pbStrength" => fmt_num(app.read(cx).settings.playback_bg_random_strength),
            "pbHue" => fmt_num(app.read(cx).settings.playback_bg_hue_offset),
            "pbSat" => fmt_num(app.read(cx).settings.playback_bg_sat_offset),
            "pbLight" => fmt_num(app.read(cx).settings.playback_bg_light_offset),
            "pbCustomColor" => app.read(cx).settings.playback_bg_custom_color.clone(),
            "pbCustomImage" => app.read(cx).settings.playback_bg_custom_image.clone(),
            "pbPackSource" => app.read(cx).settings.style_pack_source.clone(),
            "pbPluginStorage" => app.read(cx).settings.plugin_storage_dir.clone(),
            _ => String::new(),
        };
        input.update(cx, |state, cx| state.set_value(shown, window, cx));
        cx.notify();
    }
    pub(in crate::settings_window) fn pb_input_control(&self, key: &'static str, theme: &Theme, width: f32) -> AnyElement {
        self.pb_inputs
            .get(key)
            .map(|input| flat_input_box(input, width, theme))
            .unwrap_or_else(|| div().into_any_element())
    }
    /// Playback page extra card: Now Playing cover backdrop controls.
    pub(in crate::settings_window) fn playback_background_panel(
        &self,
        theme: &Theme,
        lang: Language,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = |en: &str, zh: &str| -> String {
            if lang == Language::Chinese { zh.to_string() } else { en.to_string() }
        };
        let s = self.app.read(cx).settings.clone();
        let mut rows: Vec<AnyElement> = Vec::new();
        // 背景图片清晰度：预设 100/80/50%，最后一格「自定义」可输入任意 1–100 的百分比。
        rows.push(row(
            &t("Backdrop Clarity", "背景图片清晰度"),
            &t(
                "Percentage of the cover's original top resolution (100% = full original; window size still caps it). Pick a preset or type any 1–100% in Custom.",
                "按封面原始最高分辨率的百分比取图（100% = 原图完整清晰度；窗口更小时按窗口实际需要）；可选预设，或在最后的“自定义”里输入 1–100 的任意百分比。",
            ),
            {
                let mut btns: Vec<AnyElement> = Vec::new();
                for pct in [100u32, 80, 50] {
                    let selected = s.playback_bg_clarity == pct && !self.pb_clarity_custom_open;
                    let app = self.app.clone();
                    btns.push(
                        Button::new(SharedString::from(format!("pb-clarity-{pct}")))
                            .label(SharedString::from(format!("{pct}%")))
                            .when(selected, |b| b.primary())
                            .when(!selected, |b| b.ghost())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.pb_clarity_custom_open = false;
                                let app = app.clone();
                                let _ = app.update(cx, |view, cx| {
                                    view.settings.playback_bg_clarity = pct;
                                    view.settings.save();
                                    cx.notify();
                                });
                                cx.notify();
                            }))
                            .into_any_element(),
                    );
                }
                if self.pb_clarity_custom_open {
                    btns.push(self.pb_input_control("pbClarity", theme, 76.0));
                } else {
                    let custom = !matches!(s.playback_bg_clarity, 100 | 80 | 50);
                    let current = if custom {
                        format!("{}%", s.playback_bg_clarity)
                    } else {
                        t("Custom", "自定义")
                    };
                    btns.push(
                        Button::new("pb-clarity-custom")
                            .label(SharedString::from(current))
                            .when(custom, |b| b.primary())
                            .when(!custom, |b| b.ghost())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.pb_clarity_custom_open = true;
                                let value = this.app.read(cx).settings.playback_bg_clarity.to_string();
                                if let Some(input) = this.pb_inputs.get("pbClarity") {
                                    input.update(cx, |state, cx| {
                                        state.set_value(value, window, cx);
                                        state.focus(window, cx);
                                    });
                                }
                                cx.notify();
                            }))
                            .into_any_element(),
                    );
                }
                h_flex().gap(px(5.)).items_center().children(btns).into_any_element()
            },
            theme,
        ));
        rows.push(row(
            &t("Blur Algorithm", "模糊算法"),
            &t(
                "Gaussian: smooth blur keeping the most detail; Frosted Glass: heavier blur with cool light spots and a glass sheen; Pixel: chunky mosaic.",
                "高斯：平滑模糊、保留细节最多；磨砂玻璃：更重的模糊并叠加冷白光斑与玻璃反光；像素：方块马赛克。",
            ),
            {
                let mut btns: Vec<AnyElement> = Vec::new();
                for (mode, en, zh) in [
                    (PlaybackBlurMode::Gaussian, "Gaussian", "高斯模糊"),
                    (PlaybackBlurMode::Glass, "Frosted Glass", "磨砂玻璃"),
                    (PlaybackBlurMode::Pixel, "Pixel Mosaic", "像素马赛克"),
                ] {
                    let selected = s.playback_bg_blur_mode == mode;
                    let app = self.app.clone();
                    btns.push(
                        Button::new(SharedString::from(format!("pb-blurmode-{mode:?}")))
                            .label(SharedString::from(t(en, zh)))
                            .when(selected, |b| b.primary())
                            .when(!selected, |b| b.ghost())
                            .on_click(cx.listener(move |_, _, _, cx| {
                                let app = app.clone();
                                let _ = app.update(cx, |view, cx| {
                                    view.settings.playback_bg_blur_mode = mode;
                                    view.settings.save();
                                    cx.notify();
                                });
                            }))
                            .into_any_element(),
                    );
                }
                h_flex().gap(px(5.)).items_center().children(btns).into_any_element()
            },
            theme,
        ));
        // 模糊强度紧跟在所选的模糊算法下面（属于同一组参数）。
        rows.push(row(
            &t("Blur Strength", "模糊强度"),
            &t(
                "0–100: strength of the blur algorithm chosen above; higher blurs the cover more. Type any value, then press Enter or click elsewhere.",
                "0–100：上方所选模糊算法的强度，数值越大越模糊；可直接输入，回车或移开焦点生效。",
            ),
            self.pb_input_control("pbBlur", theme, 84.0),
            theme,
        ));
        rows.push(row(
            &t("Corner Vignette", "暗角羽化"),
            &t(
                "Darken the corners of the cover backdrop to hide hard edges and merge it into the theme colour. Off draws no vignette at all.",
                "压暗封面背景的四角与边缘，遮住裁切硬边并融进主题色；关闭后完全不绘制暗角。",
            ),
            {
                let mut btns: Vec<AnyElement> = Vec::new();
                let app = self.app.clone();
                let on = s.playback_bg_vignette;
                btns.push(
                    Button::new("pb-vig-on")
                        .label(SharedString::from(t("On", "开启")))
                        .when(on, |b| b.primary())
                        .when(!on, |b| b.ghost())
                        .on_click(cx.listener(move |_, _, _, cx| {
                            let app = app.clone();
                            let _ = app.update(cx, |view, cx| {
                                view.settings.playback_bg_vignette = true;
                                view.settings.save();
                                cx.notify();
                            });
                        }))
                        .into_any_element(),
                );
                let app = self.app.clone();
                btns.push(
                    Button::new("pb-vig-off")
                        .label(SharedString::from(t("Off", "关闭")))
                        .when(!on, |b| b.primary())
                        .when(on, |b| b.ghost())
                        .on_click(cx.listener(move |_, _, _, cx| {
                            let app = app.clone();
                            let _ = app.update(cx, |view, cx| {
                                view.settings.playback_bg_vignette = false;
                                view.settings.save();
                                cx.notify();
                            });
                        }))
                        .into_any_element(),
                );
                h_flex().gap(px(5.)).items_center().children(btns).into_any_element()
            },
            theme,
        ));
        if s.playback_bg_vignette {
            rows.push(row(
                &t("Vignette Range / Strength", "暗角范围 / 强度"),
                &t(
                    "Range 0–100%: how far inward the darkening reaches; Strength 0–100%: how dark the corners get.",
                    "范围 0–100%：暗角从边缘向中心侵入的距离；强度 0–100%：四角被压暗的程度。",
                ),
                h_flex()
                    .gap(px(6.))
                    .items_center()
                    .child(self.pb_input_control("pbVigRange", theme, 76.0))
                    .child(self.pb_input_control("pbVigStrength", theme, 76.0))
                    .into_any_element(),
                theme,
            ));
        }
        rows.push(row(
            &t("Backdrop Tint Source", "背景主题色来源"),
            &t(
                "Cover extracts the dominant theme colour from the cover; Complement uses the opposite hue; Custom uses the hex below. Only the parameters of the chosen source are shown below.",
                "封面：自动提取封面主题色；撞色：使用主题色的互补色相；自定义：使用下方色号作为覆盖层颜色。下方只显示所选来源对应的参数。",
            ),
            {
                let mut btns: Vec<AnyElement> = Vec::new();
                for (mode, en, zh) in [
                    (PlaybackBackgroundColor::Cover, "Cover Theme", "封面主题色"),
                    (PlaybackBackgroundColor::Complement, "Complement", "撞色"),
                    (PlaybackBackgroundColor::Custom, "Custom", "自定义"),
                ] {
                    let selected = s.playback_bg_color == mode;
                    let app = self.app.clone();
                    btns.push(
                        Button::new(SharedString::from(format!("pb-color-{mode:?}")))
                            .label(SharedString::from(t(en, zh)))
                            .when(selected, |b| b.primary())
                            .when(!selected, |b| b.ghost())
                            .on_click(cx.listener(move |_, _, _, cx| {
                                let app = app.clone();
                                let _ = app.update(cx, |view, cx| {
                                    view.settings.playback_bg_color = mode;
                                    view.settings.save();
                                    cx.notify();
                                });
                            }))
                            .into_any_element(),
                    );
                }
                h_flex().gap(px(5.)).items_center().children(btns).into_any_element()
            },
            theme,
        ));
        // 条件显示：只有选了「自定义」才显示自定义色号；主体色 / 撞色只显示 HSL 偏差三格。
        match s.playback_bg_color {
            PlaybackBackgroundColor::Custom => {
                rows.push(row(
                    &t("Custom Overlay Colour", "自定义覆盖层颜色"),
                    &t("#RRGGBB, used when the tint source is Custom.", "十六进制 #RRGGBB，仅在背景主题色来源选择“自定义”时作为覆盖层颜色。"),
                    self.pb_input_control("pbCustomColor", theme, 108.0),
                    theme,
                ));
            }
            _ => {
                rows.push(row(
                    &t("Theme Colour Offsets (H / S / L)", "主题色偏差（色相 / 饱和度 / 明度）"),
                    &t(
                        "Three signed boxes applied on top of the dominant colour: hue −180..180°, saturation −100..100%, lightness −100..100%.",
                        "在封面主体色基础上叠加偏差，三个可正可负的输入框：色相 −180..180°，饱和度 −100..100%，明度 −100..100%。",
                    ),
                    h_flex()
                        .gap(px(6.))
                        .items_center()
                        .child(self.pb_input_control("pbHue", theme, 76.0))
                        .child(self.pb_input_control("pbSat", theme, 76.0))
                        .child(self.pb_input_control("pbLight", theme, 76.0))
                        .into_any_element(),
                    theme,
                ));
            }
        }
        let pct_row = |key: &'static str, label: String, detail: String| -> AnyElement {
            row(&label, &detail, self.pb_input_control(key, theme, 84.0), theme)
        };
        rows.push(pct_row(
            "pbCoverOp",
            t("Cover Layer Opacity", "封面层不透明度"),
            t("Percentage 0–100 of the cover image layer over the theme gradient.", "封面图层叠在主题渐变上的不透明度，百分比 0–100。"),
        ));
        rows.push(pct_row(
            "pbOverlayOp",
            t("Tint Overlay Opacity", "覆盖层不透明度"),
            t("Percentage 0–100 of the colour wash over the cover.", "颜色覆盖层叠在封面上的不透明度，百分比 0–100。"),
        ));
        rows.push(row(
            &t("Cover Motion", "封面背景动效"),
            &t(
                "Static, breathing Zoom, Pan, orbit Rotate, Zoom + Pan, or Random (a different behaviour per song). Driven by playback position.",
                "静态、缩放呼吸、平移、环绕旋转、缩放+平移组合，或随机（每首歌按曲目确定一种行为）；随播放进度运动。",
            ),
            {
                let mut btns: Vec<AnyElement> = Vec::new();
                for (mode, en, zh) in [
                    (PlaybackBackgroundMotion::Off, "Static", "静态"),
                    (PlaybackBackgroundMotion::Zoom, "Zoom", "缩放"),
                    (PlaybackBackgroundMotion::Pan, "Pan", "平移"),
                    (PlaybackBackgroundMotion::Rotate, "Rotate", "环绕旋转"),
                    (PlaybackBackgroundMotion::ZoomPan, "Zoom + Pan", "缩放 + 平移"),
                    (PlaybackBackgroundMotion::Random, "Random", "随机"),
                ] {
                    let selected = s.playback_bg_motion == mode;
                    let app = self.app.clone();
                    btns.push(
                        Button::new(SharedString::from(format!("pb-motion-{mode:?}")))
                            .label(SharedString::from(t(en, zh)))
                            .when(selected, |b| b.primary())
                            .when(!selected, |b| b.ghost())
                            .on_click(cx.listener(move |_, _, _, cx| {
                                let _ = app.update(cx, |view, cx| {
                                    view.settings.playback_bg_motion = mode;
                                    view.settings.save();
                                    cx.notify();
                                });
                            }))
                            .into_any_element(),
                    );
                }
                h_flex().flex_wrap().gap(px(5.)).items_center().children(btns).into_any_element()
            },
            theme,
        ));
        rows.push(row(
            &t("Cover Motion Speed", "封面动效速度"),
            &t("0.1–3×; type any value.", "0.1–3×，可直接输入。"),
            self.pb_input_control("pbSpeed", theme, 84.0),
            theme,
        ));
        rows.push(row(
            &t("Motion Easing", "动效缓动曲线"),
            &t(
                "Linear: constant speed; Ease In-Out: smooth sine; Ease Out: fast start then settle; Elastic: springy overshoot.",
                "线性：匀速往返；缓动：正弦平滑进出；缓出：快速起步后减速停稳；弹性：带回弹过冲。",
            ),
            {
                let mut btns: Vec<AnyElement> = Vec::new();
                for (mode, en, zh) in [
                    (PlaybackMotionEasing::Linear, "Linear", "线性"),
                    (PlaybackMotionEasing::EaseInOut, "Ease In-Out", "缓动"),
                    (PlaybackMotionEasing::EaseOut, "Ease Out", "缓出"),
                    (PlaybackMotionEasing::Elastic, "Elastic", "弹性"),
                ] {
                    let selected = s.playback_bg_motion_easing == mode;
                    let app = self.app.clone();
                    btns.push(
                        Button::new(SharedString::from(format!("pb-easing-{mode:?}")))
                            .label(SharedString::from(t(en, zh)))
                            .when(selected, |b| b.primary())
                            .when(!selected, |b| b.ghost())
                            .on_click(cx.listener(move |_, _, _, cx| {
                                let app = app.clone();
                                let _ = app.update(cx, |view, cx| {
                                    view.settings.playback_bg_motion_easing = mode;
                                    view.settings.save();
                                    cx.notify();
                                });
                            }))
                            .into_any_element(),
                    );
                }
                h_flex().gap(px(5.)).items_center().children(btns).into_any_element()
            },
            theme,
        ));
        rows.push(row(
            &t("Random Motion Strength", "随机动效强度"),
            &t(
                "0–2.5; scales how far the cover window drifts and zooms. 1 is the lively default.",
                "0–2.5，控制方形封面内视口漂移与缩放的幅度；1 为默认的活泼状态。",
            ),
            self.pb_input_control("pbStrength", theme, 84.0),
            theme,
        ));
        rows.push(row(
            &t("Custom Backdrop Image", "自定义背景图片"),
            &t(
                "Optional image URL or local file path (e.g. C:\\Pictures\\bg.jpg) used instead of the cover as the backdrop. Leave empty to use the song cover.",
                "可选：图片 URL 或本地文件路径（如 C:\\Pictures\\bg.jpg），作为播放页背景替代封面；留空则使用歌曲封面。",
            ),
            self.pb_input_control("pbCustomImage", theme, 240.0),
            theme,
        ));
        rows.push(row(
            &t("Style Pack Download Source", "样式包下载来源地址"),
            &t(
                "Base address for Beautify style packs. Empty uses the built-in default; `{id}` is replaced by the pack id (e.g. https://example.com/packs/{id}.jpack). Local packs in packs/style-packs always work offline.",
                "美化插件在线下载的来源地址；留空使用内置默认地址，`{id}` 会替换为插件包 id（如 https://example.com/packs/{id}.jpack）。本地 packs/style-packs 目录的离线安装不依赖网络。",
            ),
            self.pb_input_control("pbPackSource", theme, 240.0),
            theme,
        ));
        card(rows, theme)
    }
}
