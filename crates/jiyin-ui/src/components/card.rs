//! R3-3 卡片规格：圆角、内边距、子项间距与抬升态。
//!
//! 数值只来自设计 token；本模块只依赖 std 与 `crate::tokens`，不引用 gpui_kit。

use crate::tokens::*;

/// 卡片容器规格。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CardSpec {
    /// 圆角半径（px）。
    pub radius: f32,
    /// 卡片内边距（px）。
    pub padding: f32,
    /// 内部子项之间的间距（px）。
    pub gap: f32,
    /// 是否为抬升（带阴影）卡片。
    pub elevated: bool,
}

impl CardSpec {
    /// 默认规格：圆角 RADIUS_3、内边距 SPACE_4、间距 SPACE_3，不抬升。
    pub const fn new() -> Self {
        Self {
            radius: RADIUS_3,
            padding: SPACE_4,
            gap: SPACE_3,
            elevated: false,
        }
    }
}

impl Default for CardSpec {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_come_from_tokens() {
        let spec = CardSpec::new();
        assert_eq!(spec.radius, RADIUS_3);
        assert_eq!(spec.padding, SPACE_4);
        assert_eq!(spec.gap, SPACE_3);
        assert!(!spec.elevated);
    }

    #[test]
    fn default_impl_equals_new() {
        assert_eq!(CardSpec::default(), CardSpec::new());
    }
}
