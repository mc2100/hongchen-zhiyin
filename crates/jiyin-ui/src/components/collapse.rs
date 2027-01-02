//! R3-3 折叠条规格：标题、展开态、表头度量与控件状态优先级。
//!
//! 折叠分区标题左对齐且整行按钮铺满（[`HEADER_FILL`]）。
//! 控件状态优先级：Pressed > Hover > Focus >（展开时 Selected）> Default。

use crate::components::ControlState;

/// 折叠分区表头是否整行铺满：标题左对齐，点击 / 命中区域铺满整行。
pub const HEADER_FILL: bool = true;
/// 折叠表头默认高度：40.0 px。
pub const DEFAULT_HEADER_HEIGHT: f32 = 40.0;
/// 折叠箭头（chevron）默认尺寸：16.0 px。
pub const CHEVRON_SIZE: f32 = 16.0;

/// 折叠条规格与交互状态。
///
/// 注：含 `f32` 度量字段，故只派生 `PartialEq`，不派生 `Eq`。
#[derive(Debug, Clone, PartialEq)]
pub struct CollapseSpec {
    /// 分区标题文案。
    pub title: String,
    /// 是否展开。
    pub expanded: bool,
    /// 表头高度（px）。
    pub header_height: f32,
    /// 箭头尺寸（px）。
    pub chevron: f32,
}

impl CollapseSpec {
    /// 按标题新建折叠条：默认收起，表头 40px、箭头 16px。
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            expanded: false,
            header_height: DEFAULT_HEADER_HEIGHT,
            chevron: CHEVRON_SIZE,
        }
    }

    /// 切换展开 / 收起，返回切换后的展开态。
    pub fn toggle(&mut self) -> bool {
        self.expanded = !self.expanded;
        self.expanded
    }

    /// 依据鼠标 / 键盘交互推导控件状态。
    ///
    /// 优先级：Pressed > Hover > Focus >（展开 Selected）> Default；
    /// 同一帧只有最高优先级的状态生效。
    pub fn state(&self, hovered: bool, pressed: bool, focused: bool) -> ControlState {
        if pressed {
            ControlState::Pressed
        } else if hovered {
            ControlState::Hover
        } else if focused {
            ControlState::Focus
        } else if self.expanded {
            ControlState::Selected
        } else {
            ControlState::Default
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_starts_collapsed() {
        let c = CollapseSpec::new("设计");
        assert_eq!(c.title, "设计");
        assert!(!c.expanded);
        assert_eq!(c.header_height, DEFAULT_HEADER_HEIGHT);
        assert_eq!(c.chevron, CHEVRON_SIZE);
    }

    #[test]
    fn toggle_round_trips() {
        let mut c = CollapseSpec::new("设计");
        assert!(c.toggle());
        assert!(c.expanded);
        assert!(!c.toggle());
        assert!(!c.expanded);
    }

    #[test]
    fn state_priority_pressed_over_hover_over_focus() {
        let mut c = CollapseSpec::new("舞台");
        // 未交互且收起 → Default
        assert_eq!(c.state(false, false, false), ControlState::Default);
        // 展开 → Selected
        c.expanded = true;
        assert_eq!(c.state(false, false, false), ControlState::Selected);
        c.expanded = false;
        // 仅聚焦 → Focus
        assert_eq!(c.state(false, false, true), ControlState::Focus);
        // 悬停优先于聚焦
        assert_eq!(c.state(true, false, true), ControlState::Hover);
        // 按下优先于悬停与聚焦
        assert_eq!(c.state(true, true, true), ControlState::Pressed);
        // 按下优先于展开选中态
        c.expanded = true;
        assert_eq!(c.state(false, true, false), ControlState::Pressed);
    }

    #[test]
    fn header_fill_constant() {
        assert!(HEADER_FILL);
    }
}
