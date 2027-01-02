//! R3-3 设置行规格：行高、控件栏宽度、间距与折叠态。
//!
//! 对齐 R4-1 既有规范：行高 56px、控件栏 304px，度量数值只来自设计 token；
//! 本模块只依赖 std 与 `crate::tokens`，不引用 gpui_kit，也不绑定具体视图。

use crate::tokens::*;

/// 设置行规格：单行设置项的度量与折叠状态约定。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RowSpec {
    /// 行高（px）。
    pub height: f32,
    /// 标签 / 控件栏宽度（px）。
    pub label_width: f32,
    /// 标签与控件之间的水平间距（px）。
    pub gap: f32,
    /// 是否处于折叠态（折叠分区内的行可整体隐藏）。
    pub collapsed: bool,
}

/// 默认行高：56.0 px（对齐 `min_h 56px` 既有规范）。
pub const DEFAULT_HEIGHT: f32 = 56.0;
/// 默认控件栏宽度：304.0 px（对齐既有 304px 控件栏）。
pub const DEFAULT_LABEL_WIDTH: f32 = 304.0;

impl RowSpec {
    /// 按默认规格新建一行：56px 高、304px 栏宽、间距取 SPACE_3，展开态。
    pub const fn new() -> Self {
        Self {
            height: DEFAULT_HEIGHT,
            label_width: DEFAULT_LABEL_WIDTH,
            gap: SPACE_3,
            collapsed: false,
        }
    }

    /// 控件栏宽度；当前与标签栏同宽，预留后续拆分标签栏 / 控件栏的空间。
    pub const fn control_width(&self) -> f32 {
        self.label_width
    }

    /// 标记为折叠态（值语义，链式返回新规格）。
    pub const fn collapsed_row(mut self) -> Self {
        self.collapsed = true;
        self
    }
}

impl Default for RowSpec {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokens::SPACE_3;

    #[test]
    fn default_spec_matches_tokens_and_r41() {
        let spec = RowSpec::new();
        assert_eq!(spec.height, DEFAULT_HEIGHT);
        assert_eq!(spec.height, 56.0);
        assert_eq!(spec.label_width, DEFAULT_LABEL_WIDTH);
        assert_eq!(spec.label_width, 304.0);
        assert_eq!(spec.gap, SPACE_3);
        assert!(!spec.collapsed);
        assert_eq!(spec.control_width(), spec.label_width);
    }

    #[test]
    fn collapsed_row_switches_flag() {
        let spec = RowSpec::new();
        let folded = spec.collapsed_row();
        assert!(folded.collapsed);
        // 原值语义：原规格不受影响
        assert!(!spec.collapsed);
        // 折叠态不改度量
        assert_eq!(folded.height, spec.height);
        assert_eq!(folded.label_width, spec.label_width);
        assert_eq!(folded.gap, spec.gap);
    }

    #[test]
    fn default_impl_equals_new() {
        assert_eq!(RowSpec::default(), RowSpec::new());
    }
}
