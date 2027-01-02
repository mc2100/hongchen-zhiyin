//! 纯图标按钮规格与度量（R3-3 A 组）。
//!
//! Icon-button spec and metrics.
//!
//! 本文件只承载纯 Rust 的规格 / 状态约定与单元测试，不引用 `gpui_kit`，
//! 不做 GPUI 渲染；实际绘制在页面迁移阶段再绑定。
//!
//! This file holds pure-Rust spec / state conventions and tests only: no
//! `gpui_kit` import, no GPUI rendering.

use crate::components::ControlState;
use crate::tokens::{RADIUS_2, SPACE_1};

/// 图标按钮规格：强制要求 `label`，一处传入同时产出可访问名与 tooltip，
/// 从源头补齐纯图标控件的可访问性（R3-3 验收：aria/tooltip 覆盖率 100%）。
///
/// Icon-button spec. `label` is mandatory: it feeds both the accessible name
/// and the tooltip, so icon-only controls never ship without a name.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct IconButtonSpec {
    /// 可访问名 / tooltip 文案（一处传入，两处产出）。
    pub label: String,
    /// 激活态（如当前选中的播放 / 列表按钮），映射到 [`ControlState::Selected`]。
    pub active: bool,
    /// 禁用态，优先于一切其它状态。
    pub disabled: bool,
}

impl IconButtonSpec {
    /// 新建按钮规格，`active` / `disabled` 默认为 `false`。
    ///
    /// Construct a spec; `active` and `disabled` default to `false`.
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            active: false,
            disabled: false,
        }
    }

    /// 可访问名（aria-label），与 [`Self::tooltip`] 同源于 `label`。
    /// Accessible name; same source as the tooltip.
    pub fn aria_label(&self) -> &str {
        &self.label
    }

    /// 悬停提示文案，与 [`Self::aria_label`] 同源于 `label`。
    /// Tooltip text; same source as the accessible name.
    pub fn tooltip(&self) -> &str {
        &self.label
    }

    /// 按交互标志解析当前控件状态。
    ///
    /// Resolve the current state from interaction flags.
    ///
    /// 优先级（从高到低）：Disabled > Pressed > Hover > Focus > Selected(active)
    /// > Default。
    /// Priority: Disabled > Pressed > Hover > Focus > Selected(active) > Default.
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
        } else if self.active {
            ControlState::Selected
        } else {
            ControlState::Default
        }
    }
}

/// 图标按钮度量：尺寸 / 图标边长 / 圆角 / 热区外扩（hit slop），全部来自 token。
///
/// Icon-button metrics: box size, icon edge, corner radius and hit slop, all
/// derived from design tokens.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IconButtonMetrics {
    /// 按钮外接正方形边长（px）。
    pub size: f32,
    /// 内嵌图标边长（px）。
    pub icon: f32,
    /// 圆角半径（px）。
    pub radius: f32,
    /// 热区外扩（px），保证小按钮可点区域不小于触控目标。
    pub hit_slop: f32,
}

impl IconButtonMetrics {
    /// 默认度量：32×32 按钮，16 图标，`RADIUS_2` 圆角，`SPACE_1` 热区外扩。
    pub const DEFAULT: Self = Self {
        size: 32.0,
        icon: 16.0,
        radius: RADIUS_2,
        hit_slop: SPACE_1,
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_carries_label_to_aria_and_tooltip() {
        let spec = IconButtonSpec::new("播放");
        assert_eq!(spec.aria_label(), "播放");
        assert_eq!(spec.tooltip(), "播放");
        assert!(!spec.aria_label().is_empty());
        assert!(!spec.tooltip().is_empty());
        // 新建规格默认为非激活、非禁用。
        assert!(!spec.active);
        assert!(!spec.disabled);
    }

    #[test]
    fn state_priority_disabled_wins_over_all() {
        let mut spec = IconButtonSpec {
            label: "播放".to_string(),
            active: true,
            disabled: true,
        };
        // 即便同时按下 / 悬停 / 聚焦 / 激活，禁用态优先。
        assert_eq!(spec.state(true, true, true), ControlState::Disabled);

        spec.disabled = false;
        // 按下优先于悬停 / 聚焦 / 激活。
        assert_eq!(spec.state(true, true, true), ControlState::Pressed);
        // 悬停优先于聚焦 / 激活。
        assert_eq!(spec.state(true, false, true), ControlState::Hover);
        // 聚焦优先于激活。
        assert_eq!(spec.state(false, false, true), ControlState::Focus);
        // 无交互标志时，激活态落到 Selected。
        assert_eq!(spec.state(false, false, false), ControlState::Selected);

        spec.active = false;
        // 全部为空则为默认态。
        assert_eq!(spec.state(false, false, false), ControlState::Default);
    }

    #[test]
    fn state_priority_each_branch_explicitly() {
        let base = IconButtonSpec::new("切换");
        // 禁用分支独立验证。
        let mut disabled = IconButtonSpec {
            label: "切换".to_string(),
            active: false,
            disabled: true,
        };
        assert_eq!(disabled.state(false, false, false), ControlState::Disabled);

        // 按下 + 悬停同时成立 → Pressed。
        assert_eq!(base.state(true, true, false), ControlState::Pressed);
        // 悬停 + 聚焦同时成立 → Hover。
        assert_eq!(base.state(true, false, true), ControlState::Hover);
        // 仅聚焦 → Focus。
        assert_eq!(base.state(false, false, true), ControlState::Focus);
        // 无交互 → Default。
        assert_eq!(base.state(false, false, false), ControlState::Default);

        // 激活态在无交互时为 Selected。
        disabled.disabled = false;
        disabled.active = true;
        assert_eq!(disabled.state(false, false, false), ControlState::Selected);
    }

    #[test]
    fn default_metrics_come_from_tokens() {
        let m = IconButtonMetrics::DEFAULT;
        assert_eq!(m.size, 32.0);
        assert_eq!(m.icon, 16.0);
        assert_eq!(m.radius, RADIUS_2);
        assert_eq!(m.hit_slop, SPACE_1);
        // 图标应小于按钮边长，热区外扩为正。
        assert!(m.icon < m.size);
        assert!(m.hit_slop > 0.0);
    }
}
