//! 公共组件骨架（R3-3）：token 驱动的规格、度量与控件状态约定。
//!
//! Public component skeleton (R3-3): token-driven specs, metrics and control
//! state conventions.
//!
//! 本批仅提供纯数据规格与测试，不涉及 GPUI 渲染；后续页面迁移时再绑定绘制。
//! This batch ships pure data specs and tests only; GPUI rendering is wired up
//! later when individual pages migrate.
//!
//! 子模块分工（B 组同伴负责 `row / card / collapse / tabs`，本组负责
//! `icon_button / switch / field`）：
//! - [`row`]：横向排布行（B 组）。
//! - [`card`]：卡片容器（B 组）。
//! - [`collapse`]：折叠分区（B 组）。
//! - [`icon_button`]：纯图标按钮规格与度量（A 组）。
//! - [`switch`]：开关规格与轨道度量（A 组）。
//! - [`field`]：数值 / 文本输入域规格（A 组）。
//! - [`tabs`]：标签页（B 组）。

pub mod row;
pub mod card;
pub mod collapse;
pub mod icon_button;
pub mod switch;
pub mod field;
pub mod tabs;

/// 控件六态（R3-4 状态矩阵页约定）。
///
/// The six control states used by the R3-4 state-matrix audit page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ControlState {
    /// 静止默认态。
    Default,
    /// 指针悬停。
    Hover,
    /// 按下（按住未松开）。
    Pressed,
    /// 选中 / 开启（如开关 on、激活态图标）。
    Selected,
    /// 禁用，不响应交互。
    Disabled,
    /// 键盘 / 焦点停留。
    Focus,
}

impl ControlState {
    /// 全部六态，顺序与 R3-4 状态矩阵一致。
    pub const ALL: [ControlState; 6] = [
        Self::Default,
        Self::Hover,
        Self::Pressed,
        Self::Selected,
        Self::Disabled,
        Self::Focus,
    ];

    /// 语义名：`"default" / "hover" / "pressed" / "selected" / "disabled" / "focus"`。
    /// Semantic name used in tests, theming keys and the state matrix.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Hover => "hover",
            Self::Pressed => "pressed",
            Self::Selected => "selected",
            Self::Disabled => "disabled",
            Self::Focus => "focus",
        }
    }

    /// 是否可交互：禁用态之外均视为可交互。
    /// Whether the state accepts interaction; only [`ControlState::Disabled`]
    /// does not.
    pub const fn is_interactive(self) -> bool {
        !matches!(self, Self::Disabled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_contains_exactly_six_states() {
        assert_eq!(ControlState::ALL.len(), 6);
        // 六态互不重复。
        for (i, a) in ControlState::ALL.iter().enumerate() {
            for b in ControlState::ALL.iter().skip(i + 1) {
                assert_ne!(a, b, "六态不得重复");
            }
        }
    }

    #[test]
    fn name_roundtrip_and_expected_strings() {
        let expected = [
            ControlState::Default,
            ControlState::Hover,
            ControlState::Pressed,
            ControlState::Selected,
            ControlState::Disabled,
            ControlState::Focus,
        ];
        let names: [&str; 6] = [
            "default", "hover", "pressed", "selected", "disabled", "focus",
        ];
        for (state, name) in expected.iter().zip(names.iter()) {
            assert_eq!(state.name(), *name);
            assert!(!state.name().is_empty());
        }
        // 每个语义名在 ALL 中恰好出现一次。
        for name in names {
            let count = ControlState::ALL.iter().filter(|s| s.name() == name).count();
            assert_eq!(count, 1, "语义名 {name} 应唯一");
        }
    }

    #[test]
    fn disabled_is_the_only_non_interactive_state() {
        for state in ControlState::ALL {
            if state == ControlState::Disabled {
                assert!(!state.is_interactive());
            } else {
                assert!(state.is_interactive());
            }
        }
        assert!(!ControlState::Disabled.is_interactive());
    }
}
