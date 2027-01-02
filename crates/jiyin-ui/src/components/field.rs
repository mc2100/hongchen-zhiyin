//! 数值 / 文本输入域规格（R3-3 A 组）。
//!
//! Input field spec (numeric / text).
//!
//! 本文件只承载纯 Rust 的规格 / 状态约定与单元测试，不引用 `gpui_kit`，
//! 不做 GPUI 渲染；实际绘制在页面迁移阶段再绑定。
//!
//! Pure-Rust spec / state conventions and tests only; no `gpui_kit` import,
//! no GPUI rendering.

use crate::components::ControlState;

/// 输入域规格：标签、当前值与控件宽度。
///
/// Input field spec: label, current value and control width.
///
/// 输入域没有禁用字段：禁用态由上层行 / 面板整体控制，这里的状态解析只覆盖
/// Pressed / Hover / Focus / Default 四态。
/// The field itself has no disabled flag; disabled is owned by the enclosing
/// row / panel, so state resolution only covers Pressed / Hover / Focus /
/// Default.
///
/// 含 `f32` 宽度字段，故不派生 `Eq` / `Hash`（f32 不满足）。
/// Carries an `f32` width, so `Eq` / `Hash` are intentionally not derived.
#[derive(Debug, Clone, PartialEq)]
pub struct FieldSpec {
    /// 标签文案（可访问名 / tooltip 同源）。
    pub label: String,
    /// 当前值文本。
    pub value: String,
    /// 控件宽度（px）；数值输入框固定宽度，不随文案长度伸缩。
    pub width: f32,
}

/// 数值输入框固定宽度约定（px）。
///
/// Fixed width convention for numeric inputs (px).
pub const DEFAULT_WIDTH: f32 = 96.0;

impl FieldSpec {
    /// 构造数值输入域：宽度取 [`DEFAULT_WIDTH`]，与标签 / 数值长度无关。
    ///
    /// Build a numeric field; width is [`DEFAULT_WIDTH`], independent of
    /// label / value length.
    pub fn numeric(label: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            value: value.into(),
            width: DEFAULT_WIDTH,
        }
    }

    /// 控件渲染宽度（px）。
    /// Control width in px.
    pub fn control_width(&self) -> f32 {
        self.width
    }

    /// 按交互标志解析当前控件状态。
    ///
    /// Resolve the current state from interaction flags.
    ///
    /// 优先级（无禁用、无选中分支）：Pressed > Hover > Focus > Default。
    /// Priority (no disabled / selected branch): Pressed > Hover > Focus >
    /// Default.
    pub fn state(
        &self,
        hovered: bool,
        pressed: bool,
        focused: bool,
    ) -> ControlState {
        if pressed {
            ControlState::Pressed
        } else if hovered {
            ControlState::Hover
        } else if focused {
            ControlState::Focus
        } else {
            ControlState::Default
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numeric_field_uses_default_width() {
        let field = FieldSpec::numeric("音量", "80");
        assert_eq!(field.width, DEFAULT_WIDTH);
        assert_eq!(field.control_width(), DEFAULT_WIDTH);
        assert_eq!(field.label, "音量");
        assert_eq!(field.value, "80");
    }

    #[test]
    fn numeric_width_does_not_grow_with_text_length() {
        // 长标签 + 长数值：宽度仍为固定值，不随文案伸缩。
        let long = FieldSpec::numeric(
            "一个非常长的标签用来验证固定宽度",
            "12345678901234567890",
        );
        assert_eq!(long.control_width(), DEFAULT_WIDTH);
        assert!(long.label.len() > 6);
        assert!(long.value.len() > 6);

        let short = FieldSpec::numeric("音", "8");
        assert_eq!(short.control_width(), DEFAULT_WIDTH);
    }

    #[test]
    fn state_priority_pressed_hover_focus_default() {
        let field = FieldSpec::numeric("音量", "80");

        // 按下优先于悬停 / 聚焦。
        assert_eq!(field.state(true, true, true), ControlState::Pressed);
        assert_eq!(field.state(false, true, false), ControlState::Pressed);
        // 悬停优先于聚焦。
        assert_eq!(field.state(true, false, true), ControlState::Hover);
        assert_eq!(field.state(true, false, false), ControlState::Hover);
        // 仅聚焦 → Focus。
        assert_eq!(field.state(false, false, true), ControlState::Focus);
        // 无交互 → Default。
        assert_eq!(field.state(false, false, false), ControlState::Default);
    }

    #[test]
    fn default_width_is_positive_and_reasonable() {
        assert!(DEFAULT_WIDTH > 0.0);
        assert_eq!(DEFAULT_WIDTH, 96.0);
    }
}
