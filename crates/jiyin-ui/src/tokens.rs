//! R3-1 设计 token 单一真源：间距 / 圆角 / 字号。
//!
//! 本模块只依赖 std，不引用 gpui_kit 或其它 crate 内模块，供组件层与各页面统一引用。
//! 迁移存量 `px(...)` 写法时，按文件分批替换引用（设置页 → 播放栏 → 侧栏 / 首页 →
//! Now Playing → 插件页），不做一次性全局替换，避免大面积视觉漂移。
//!
//! ## 字号语义档位（7 档）
//!
//! | 语义名 | 枚举      | 字号 (px) |
//! | ------ | --------- | --------- |
//! | caption | `Caption` | 11.0 |
//! | meta    | `Meta`    | 12.0 |
//! | body-sm | `BodySm`  | 13.0 |
//! | body    | `Body`    | 15.0 |
//! | title   | `Title`   | 17.0 |
//! | card    | `Card`    | 20.0 |
//! | hero    | `Hero`    | 26.0 |
//!
//! 收敛目标：消除同语义字号 11 / 11.5 / 12 / 12.5 并存的问题，统一到上述 7 档的
//! 固定档位；同语义文字只能引用对应 token，不得再出现零散小数值。

// ---------------------------------------------------------------------------
// 间距（4 / 8 / 12 / 16 / 24 / 32）
// ---------------------------------------------------------------------------

/// 间距第 1 档：4.0 px。
pub const SPACE_1: f32 = 4.0;
/// 间距第 2 档：8.0 px。
pub const SPACE_2: f32 = 8.0;
/// 间距第 3 档：12.0 px。
pub const SPACE_3: f32 = 12.0;
/// 间距第 4 档：16.0 px。
pub const SPACE_4: f32 = 16.0;
/// 间距第 5 档：24.0 px。
pub const SPACE_5: f32 = 24.0;
/// 间距第 6 档：32.0 px。
pub const SPACE_6: f32 = 32.0;

/// 间距档位表，下标 0..5 对应 1..6 档。
pub const SPACING: [f32; 6] = [SPACE_1, SPACE_2, SPACE_3, SPACE_4, SPACE_5, SPACE_6];

/// 按档位取间距。
///
/// - `step` 为 `1..=6` 时返回 `SPACING[step - 1]`；
/// - `step == 0` 或越界（大于 6）返回 `0.0`，调用方无需额外判空。
pub fn space(step: u8) -> f32 {
    match step {
        1..=6 => SPACING[step as usize - 1],
        _ => 0.0,
    }
}

// ---------------------------------------------------------------------------
// 圆角（4 / 8 / 12 / 16）
// ---------------------------------------------------------------------------

/// 圆角第 1 级：4.0 px。
pub const RADIUS_1: f32 = 4.0;
/// 圆角第 2 级：8.0 px。
pub const RADIUS_2: f32 = 8.0;
/// 圆角第 3 级：12.0 px。
pub const RADIUS_3: f32 = 12.0;
/// 圆角第 4 级：16.0 px。
pub const RADIUS_4: f32 = 16.0;

/// 圆角等级表，下标 0..3 对应 1..4 级。
pub const RADII: [f32; 4] = [RADIUS_1, RADIUS_2, RADIUS_3, RADIUS_4];

/// 按等级取圆角。
///
/// - `level` 为 `1..=4` 时返回 `RADII[level - 1]`；
/// - `level == 0` 或越界（大于 4）返回 `0.0`。
pub fn radius(level: u8) -> f32 {
    match level {
        1..=4 => RADII[level as usize - 1],
        _ => 0.0,
    }
}

// ---------------------------------------------------------------------------
// 字号（7 档：11 / 12 / 13 / 15 / 17 / 20 / 26）
// ---------------------------------------------------------------------------

/// 注释 / 角注字号：11.0 px。
pub const FONT_CAPTION: f32 = 11.0;
/// 元信息字号：12.0 px。
pub const FONT_META: f32 = 12.0;
/// 小号正文字号：13.0 px。
pub const FONT_BODY_SM: f32 = 13.0;
/// 正文字号：15.0 px。
pub const FONT_BODY: f32 = 15.0;
/// 标题字号：17.0 px。
pub const FONT_TITLE: f32 = 17.0;
/// 卡片标题字号：20.0 px。
pub const FONT_CARD: f32 = 20.0;
/// 主视觉 / 英雄字号：26.0 px。
pub const FONT_HERO: f32 = 26.0;

/// 字号语义档位。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FontTier {
    Caption,
    Meta,
    BodySm,
    Body,
    Title,
    Card,
    Hero,
}

impl FontTier {
    /// 全部档位，按字号从小到大排列。
    pub const ALL: [FontTier; 7] = [
        FontTier::Caption,
        FontTier::Meta,
        FontTier::BodySm,
        FontTier::Body,
        FontTier::Title,
        FontTier::Card,
        FontTier::Hero,
    ];

    /// 语义名：`"caption" / "meta" / "body-sm" / "body" / "title" / "card" / "hero"`。
    pub const fn name(self) -> &'static str {
        match self {
            FontTier::Caption => "caption",
            FontTier::Meta => "meta",
            FontTier::BodySm => "body-sm",
            FontTier::Body => "body",
            FontTier::Title => "title",
            FontTier::Card => "card",
            FontTier::Hero => "hero",
        }
    }

    /// 对应字号（px）。
    pub const fn px(self) -> f32 {
        match self {
            FontTier::Caption => FONT_CAPTION,
            FontTier::Meta => FONT_META,
            FontTier::BodySm => FONT_BODY_SM,
            FontTier::Body => FONT_BODY,
            FontTier::Title => FONT_TITLE,
            FontTier::Card => FONT_CARD,
            FontTier::Hero => FONT_HERO,
        }
    }

    /// 按语义名反查档位；未识别返回 `None`。
    pub fn from_name(name: &str) -> Option<FontTier> {
        match name {
            "caption" => Some(FontTier::Caption),
            "meta" => Some(FontTier::Meta),
            "body-sm" => Some(FontTier::BodySm),
            "body" => Some(FontTier::Body),
            "title" => Some(FontTier::Title),
            "card" => Some(FontTier::Card),
            "hero" => Some(FontTier::Hero),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spacing_values_monotonic_and_match_array() {
        let expected = [SPACE_1, SPACE_2, SPACE_3, SPACE_4, SPACE_5, SPACE_6];
        assert_eq!(SPACING.len(), 6);
        assert_eq!(SPACING, expected);
        for pair in SPACING.windows(2) {
            assert!(pair[0] < pair[1], "间距必须单调递增");
        }
    }

    #[test]
    fn radii_values_monotonic_and_match_array() {
        let expected = [RADIUS_1, RADIUS_2, RADIUS_3, RADIUS_4];
        assert_eq!(RADII.len(), 4);
        assert_eq!(RADII, expected);
        for pair in RADII.windows(2) {
            assert!(pair[0] < pair[1], "圆角必须单调递增");
        }
    }

    #[test]
    fn space_boundaries() {
        assert_eq!(space(0), 0.0);
        assert_eq!(space(7), 0.0);
        assert_eq!(space(255), 0.0);
        assert_eq!(space(1), 4.0);
        assert_eq!(space(6), 32.0);
        for step in 1..=6 {
            assert_eq!(space(step), SPACING[step as usize - 1]);
        }
    }

    #[test]
    fn radius_boundaries() {
        assert_eq!(radius(0), 0.0);
        assert_eq!(radius(5), 0.0);
        assert_eq!(radius(255), 0.0);
        assert_eq!(radius(1), 4.0);
        assert_eq!(radius(4), 16.0);
        for level in 1..=4 {
            assert_eq!(radius(level), RADII[level as usize - 1]);
        }
    }

    #[test]
    fn font_tier_all_and_px_match_constants() {
        assert_eq!(FontTier::ALL.len(), 7);
        let expected_px = [
            FONT_CAPTION,
            FONT_META,
            FONT_BODY_SM,
            FONT_BODY,
            FONT_TITLE,
            FONT_CARD,
            FONT_HERO,
        ];
        for (tier, px) in FontTier::ALL.iter().zip(expected_px.iter()) {
            assert_eq!(tier.px(), *px);
        }
        for pair in FontTier::ALL.windows(2) {
            assert!(pair[0].px() < pair[1].px(), "字号必须单调递增");
        }
    }

    #[test]
    fn font_tier_name_roundtrip() {
        for tier in FontTier::ALL {
            let name = tier.name();
            let parsed = FontTier::from_name(name);
            assert_eq!(parsed, Some(tier));
        }
        assert_eq!(FontTier::from_name("unknown"), None);
        assert_eq!(FontTier::from_name(""), None);
        assert_eq!(FontTier::from_name("BODY"), None);
    }
}
