use super::*;

impl SettingsWindow {
    /// Reads how the coding agents stand with the app when the Agents page
    /// opens, as `refreshAgentSetups` in `ui_agents.go` does.
    pub(in crate::settings_window) fn ensure_agents(&mut self, cx: &mut Context<Self>) {
        let fresh = self
            .agent_read_at
            .map(|at| at.elapsed() < std::time::Duration::from_secs(2))
            .unwrap_or(false);
        if !fresh {
            self.refresh_agents(cx);
        }
    }
    /// Reads the agents' configurations off the UI thread, as Go's
    /// `refreshAgentSetups` does.
    pub(in crate::settings_window) fn refresh_agents(&mut self, cx: &mut Context<Self>) {
        if self.agent_reading {
            return;
        }
        self.agent_reading = true;
        let (tx, rx) = std::sync::mpsc::channel();
        let (exe, _) = crate::agents::agent_command();
        std::thread::spawn(move || {
            let _ = tx.send(crate::agents::read_setups(&exe));
        });
        cx.spawn(async move |this, cx| {
            for _ in 0..120 {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(30))
                    .await;
                if let Ok(setups) = rx.try_recv() {
                    let _ = this.update(cx, |this, cx| {
                        this.agent_reading = false;
                        this.agent_read_at = Some(std::time::Instant::now());
                        let working: Vec<String> = this
                            .agent_setups
                            .iter()
                            .filter(|(_, s)| s.working)
                            .map(|(id, _)| id.clone())
                            .collect();
                        this.agent_setups = setups;
                        for id in working {
                            if let Some(s) = this.agent_setups.get_mut(&id) {
                                s.working = true;
                            }
                        }
                        cx.notify();
                    });
                    return;
                }
            }
            let _ = this.update(cx, |this, cx| {
                this.agent_reading = false;
                this.agent_read_at = Some(std::time::Instant::now());
                cx.notify();
            });
        })
        .detach();
    }
    /// Adds the app to one of the agents, off the UI thread, and says how it
    /// went in a toast, as `addAgent` in `ui_agents.go` does.
    pub(in crate::settings_window) fn add_agent(&mut self, index: usize, cx: &mut Context<Self>) {
        let ag = &crate::agents::AGENT_APPS[index];
        let id = ag.id.to_string();
        let mut setup = self.agent_setups.get(&id).copied().unwrap_or_default();
        if setup.working {
            return;
        }
        let had = setup.added;
        setup.working = true;
        self.agent_setups.insert(id.clone(), setup);
        cx.notify();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let result = crate::agents::add_to_agent(ag, had);
            let _ = tx.send(result);
        });
        let app = self.app.clone();
        cx.spawn(async move |this, cx| {
            for _ in 0..1200 {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(50))
                    .await;
                let Ok(result) = rx.try_recv() else {
                    continue;
                };
                let lang = app.read_with(cx, |view, _| view.lang);
                let name = crate::agents::AGENT_APPS[index].name;
                let mut copy: Option<String> = None;
                let message = match result {
                    Ok(crate::agents::AddOutcome::NoCli { command }) => {
                        copy = Some(command);
                        match lang {
                            Language::Chinese => format!(
                                "这台电脑上没有找到 {name}：已复制添加命令，请在终端中运行"
                            ),
                            _ => format!(
                                "{name} isn't installed here: its command is copied, to run in a terminal"
                            ),
                        }
                    }
                    Ok(crate::agents::AddOutcome::Opening) => match lang {
                        Language::Chinese => format!("请在 {name} 中确认以完成添加"),
                        _ => format!("Confirm in {name} to finish"),
                    },
                    Ok(crate::agents::AddOutcome::Added) => match lang {
                        Language::Chinese => format!("已添加到 {name}：开启新会话即可使用"),
                        _ => format!("Added to {name}: start a new session to use it"),
                    },
                    Err(err) => {
                        let first = err.lines().next().unwrap_or("").trim().to_string();
                        match lang {
                            Language::Chinese => {
                                format!("无法添加到 {name}：{first}")
                            }
                            _ => format!("Couldn't add Hongchen Zhiyin to {name}: {first}"),
                        }
                    }
                };
                let _ = this.update(cx, |this, cx| {
                    if let Some(s) = this.agent_setups.get_mut(&id) {
                        s.working = false;
                    }
                    if let Some(command) = copy {
                        cx.write_to_clipboard(ClipboardItem::new_string(command));
                    }
                    app.update(cx, |view, cx| view.toast(message, cx));
                    this.agent_read_at = None;
                    this.refresh_agents(cx);
                    cx.notify();
                });
                return;
            }
        })
        .detach();
    }
    /// The Agents page: whether coding agents may play music, who is
    /// connected and what they did lately, each agent the app can be added
    /// to, and the command and JSON for any other agent, as
    /// `agentSettings` in `ui_agents.go` builds it.
    pub(in crate::settings_window) fn agents_page(&self, theme: &Theme, lang: Language, cx: &mut Context<Self>) -> AnyElement {
        let (names, activity) = {
            let app = self.app.read(cx);
            let names = app
                .agents
                .as_ref()
                .map(|host| host.state.connected())
                .unwrap_or_default();
            let activity = app
                .agents
                .as_ref()
                .map(|host| host.state.activity())
                .unwrap_or_default();
            (names, activity)
        };
        let agent_green = Hsla::from(Rgba {
            r: 0.141,
            g: 0.682,
            b: 0.337,
            a: 1.0,
        });
        let chinese = lang == Language::Chinese;
        let mut blocks: Vec<AnyElement> = Vec::new();

        // The switch at the top.
        let control = self.app_control(AppSettingKind::Agents, theme, lang, cx);
        blocks.push(card(
            vec![row(
                i18n::tr(lang, "Let Coding Agents Play Music"),
                i18n::tr(lang, "Let coding agents play and queue music over MCP"),
                control,
                theme,
            )],
            theme,
        ));

        // Who is connected, and what they did lately.
        let status = if names.is_empty() {
            i18n::tr(
                lang,
                "No agent is connected. Agents connect as they start, once Hongchen Zhiyin is added to them.",
            )
            .to_string()
        } else {
            let joined = names.join(if chinese { "、" } else { ", " });
            match lang {
                Language::Chinese => format!("已连接：{joined}"),
                _ => format!("Connected: {joined}"),
            }
        };
        let mut connected_rows: Vec<AnyElement> = Vec::new();
        connected_rows.push(
            h_flex()
                .w_full()
                .gap(px(8.))
                .items_center()
                .child(
                    div()
                        .size(px(8.))
                        .flex_shrink_0()
                        .rounded(px(4.))
                        .bg(if names.is_empty() {
                            theme.muted_foreground.opacity(0.35)
                        } else {
                            agent_green
                        }),
                )
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .text_size(px(13.))
                        .font_medium()
                        .line_height(relative(1.4))
                        .text_color(theme.foreground)
                        .child(status),
                )
                .into_any_element(),
        );
        if activity.is_empty() {
            connected_rows.push(
                div()
                    .pl(px(16.))
                    .text_size(px(12.))
                    .line_height(relative(1.4))
                    .text_color(theme.muted_foreground)
                    .child(i18n::tr(lang, "Try asking an agent to “play something calm while I refactor”, “tell me about this song” or “make a playlist of 90s Britpop”."))
                    .into_any_element(),
            );
        } else {
            let now = std::time::SystemTime::now();
            let rows: Vec<AnyElement> = activity
                .iter()
                .map(|act| {
                    h_flex()
                        .w_full()
                        .gap(px(6.))
                        .items_center()
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_size(px(12.))
                                .font_semibold()
                                .text_color(theme.muted_foreground)
                                .child(act.who.clone()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(12.))
                                .text_color(theme.muted_foreground)
                                .child(crate::agents::localize_activity(
                                    &act.what,
                                    lang == crate::settings::Language::Chinese,
                                )),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_size(px(12.))
                                .text_color(theme.muted_foreground.opacity(0.55))
                                .child(crate::agents::ago(act.at, now, lang)),
                        )
                        .into_any_element()
                })
                .collect();
            connected_rows.push(
                v_flex()
                    .w_full()
                    .pl(px(16.))
                    .gap(px(4.))
                    .children(rows)
                    .into_any_element(),
            );
        }
        blocks.push(group(
            &format!(
                "{} {}",
                i18n::tr(lang, "Connected"),
                i18n::tr(lang, "Agents")
            ),
            card(
                vec![v_flex()
                    .w_full()
                    .px(px(16.))
                    .py(px(12.))
                    .gap(px(8.))
                    .children(connected_rows)
                    .into_any_element()],
                theme,
            ),
            theme,
        ));

        // Each agent the app can be added to.
        for (index, ag) in crate::agents::AGENT_APPS.iter().enumerate() {
            let setup = self
                .agent_setups
                .get(ag.id)
                .copied()
                .unwrap_or_default();
            let connected = names.iter().any(|n| n == ag.name);
            let status = if connected {
                i18n::tr(lang, "Connected").to_string()
            } else if setup.working && ag.link {
                match lang {
                    Language::Chinese => format!("正在打开 {}…", ag.name),
                    _ => format!("Opening {}…", ag.name),
                }
            } else if setup.working {
                i18n::tr(lang, "Adding…").to_string()
            } else if !setup.known {
                i18n::tr(lang, "Checking…").to_string()
            } else if setup.stale {
                i18n::tr(
                    lang,
                    "Added from another place: add it again to use this app",
                )
                .to_string()
            } else if setup.added {
                i18n::tr(lang, "Start a new session of it to use Hongchen Zhiyin").to_string()
            } else if ag.link {
                match lang {
                    Language::Chinese => format!("打开 {} 以添加红尘之音", ag.name),
                    _ => format!("Opens {} to add Hongchen Zhiyin", ag.name),
                }
            } else {
                i18n::tr(lang, "Not added yet").to_string()
            };
            let added_clean = setup.known && setup.added && !setup.stale && !setup.working;
            let right: AnyElement = if added_clean {
                h_flex()
                    .gap(px(5.))
                    .items_center()
                    .px(px(4.))
                    .child(
                        Icon::new(IconName::Check)
                            .size(px(14.))
                            .text_color(agent_green),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_medium()
                            .text_color(agent_green)
                            .child(i18n::tr(lang, "Added")),
                    )
                    .into_any_element()
            } else {
                let label = if setup.stale {
                    i18n::tr(lang, "Update")
                } else {
                    i18n::tr(lang, "Add")
                };
                Button::new(SharedString::from(format!("settings-add-{}", ag.id)))
                    .label(label)
                    .ghost()
                    .disabled(setup.working)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.add_agent(index, cx);
                    }))
                    .into_any_element()
            };
            let row_element = h_flex()
                .w_full()
                .min_h(px(48.))
                .px(px(16.))
                .py(px(12.))
                .gap(px(16.))
                .items_center()
                .border_b_1()
                .border_color(theme.border)
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(3.))
                        .child(
                            div()
                                .text_size(px(13.5))
                                .font_medium()
                                .text_color(theme.foreground)
                                .child(ag.name),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .line_height(relative(1.4))
                                .text_color(theme.muted_foreground)
                                .child(status),
                        ),
                )
                .child(right)
                .into_any_element();
            blocks.push(group(ag.name, card(vec![row_element], theme), theme));
        }

        // The command and JSON for any other agent.
        let (exe, args) = crate::agents::agent_command();
        let command = crate::agents::shell_quote(&exe, &args);
        let json = crate::agents::agent_server_config();
        let app_for_copy = self.app.clone();
        let header = h_flex()
            .w_full()
            .gap(px(16.))
            .items_center()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(3.))
                    .child(
                        div()
                            .text_size(px(13.5))
                            .font_medium()
                            .text_color(theme.foreground)
                            .child(i18n::tr(lang, "Other Agents")),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .line_height(relative(1.4))
                            .text_color(theme.muted_foreground)
                            .child(i18n::tr(lang, "Add a server over stdio that runs this command, or paste the JSON into the agent's MCP settings")),
                    ),
            )
            .child(
                Button::new("settings-copy-json")
                    .label(i18n::tr(lang, "Copy JSON"))
                    .ghost()
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(json.clone()));
                        let message = i18n::tr(lang, "Copied").to_string();
                        app_for_copy.update(cx, |view, cx| view.toast(message, cx));
                    })),
            )
            .into_any_element();
        let command_box = div()
            .w_full()
            .px(px(10.))
            .py(px(8.))
            .rounded(px(8.))
            .bg(theme.muted)
            .font_family("monospace")
            .text_size(px(11.5))
            .line_height(relative(1.5))
            .text_color(theme.muted_foreground)
            .child(command)
            .into_any_element();
        blocks.push(group(
            &format!("{} MCP JSON", i18n::tr(lang, "Other Agents")),
            card(
                vec![div()
                    .w_full()
                    .px(px(16.))
                    .py(px(12.))
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(header)
                    .child(command_box)
                    .into_any_element()],
                theme,
            ),
            theme,
        ));

        v_flex().w_full().gap(px(8.)).children(blocks).into_any_element()
    }
}
