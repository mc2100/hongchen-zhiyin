//! 开关（toggle）规格与轨道度量（R3-3 A 组）。
//!
//! Toggle switch spec and track metrics.
//!
//! 本文件只承载纯 Rust 的规格 / 状态约定与单元测试，不引用 `gpui_kit`，
//! 不做 GPUI 渲染；实际绘制在页面迁移阶段再绑定。
//!
//! Pure-Rust spec / state conventions and tests only; no `gpui_kit` import,
//! no GPUI rendering.

use crate::components::ControlState;

/// 开关规格：`label` 同时作为可访问名与 tooltip，`on` 映射到 Selected 态。
///
/// Switch spec. `label` feeds both the accessible name and the tooltip;
/// `on` maps to [`ControlState::Selected`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SwitchSpec {
    /// 可访问名 / tooltip 文案（一处传入，两处产出）。
    pub label: String,
    /// 开关当前是否开启；开启态映射到 [`ControlState::Selected`]。
    pub on: bool,
    /// 禁用态，优先于一切其它状态。
    pub disabled: bool,
}

impl SwitchSpec {
    /// 新建开关规格，`on` / `disabled` 默认为 `false`。
    ///
    /// Construct a spec; `on` and `disabled` default to `false`.
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            on: false,
            disabled: false,
        }
    }

    /// 可访问名（aria-label），与 [`Self::tooltip`] 同源。
    pub fn aria_label(&self) -> &str {
        &self.label
    }

    /// 悬停提示文案，与 [`Self::aria_label`] 同源。
    pub fn tooltip(&self) -> &str {
        &self.label
    }

    /// 按交互标志解析当前控件状态。
    ///
    /// Resolve the current state from interaction flags.
    ///
    /// 优先级与图标按钮一致：Disabled > Pressed > Hover > Focus > Selected(on)
    /// > Default。
    /// Priority mirrors the icon button: Disabled > Pressed > Hover > Focus >
    /// Selected(on) > Default.
    pub fn state(
        &self,
        hovered: bool,
        pressed: bool,
        focused: bool,
    ) -> ControlState {
        if self.disabled {
            ControlState::Disabled
        } else if pressed {
            ControlState::Pressed
        } else if hovered {
            ControlState::Hover
        } else if focused {
            ControlState::Focus
        } else if self.on {
            ControlState::Selected
        } else {
            ControlState::Default
        }
    }
}

/// 开关轨道宽度（px）。
/// Track width in px.
pub const TRACK_W: f32 = 36.0;
/// 开关轨道高度（px）。
/// Track height in px.
pub const TRACK_H: f32 = 20.0;
/// 滑块直径（px）。
///
/// Knob diameter in px; 取 RADIUS_4 的高度语义（16 px 圆形滑块），
/// 轨道内上下各留 2 px 间隙。
pub const KNOB: f32 = 16.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_carries_label_to_aria_and_tooltip() {
        let spec = SwitchSpec::new("悬浮歌词");
        assert_eq!(spec.aria_label(), "悬浮歌词");
        assert_eq!(spec.tooltip(), "悬浮歌词");
        assert!(!spec.aria_label().is_empty());
        assert!(!spec.tooltip().is_empty());
        assert!(!spec.on);
        assert!(!spec.disabled);
    }

    #[test]
    fn state_priority_matches_icon_button() {
        let mut spec = SwitchSpec {
            label: "悬浮歌词".to_string(),
            on: true,
            disabled: true,
        };
        // 禁用优先于一切。
        assert_eq!(spec.state(true, true, true), ControlState::Disabled);

        spec.disabled = false;
        assert_eq!(spec.state(true, true, true), ControlState::Pressed);
        assert_eq!(spec.state(true, false, true), ControlState::Hover);
        assert_eq!(spec.state(false, false, true), ControlState::Focus);
        assert_eq!(spec.state(false, false, false), ControlState::Selected);

        spec.on = false;
        assert_eq!(spec.state(false, false, false), ControlState::Default);
    }

    #[test]
    fn track_and_knob_constants_are_consistent() {
        assert_eq!(TRACK_W, 36.0);
        assert_eq!(TRACK_H, 20.0);
        assert_eq!(KNOB, 16.0);
        // 滑块直径小于轨道高度，轨道内可容纳上下等距间隙。
        assert!(KNOB < TRACK_H);
        assert!(TRACK_W > TRACK_H);
        let vertical_gap = (TRACK_H - KNOB) / 2.0;
        assert!(vertical_gap > 0.0);
    }
}
