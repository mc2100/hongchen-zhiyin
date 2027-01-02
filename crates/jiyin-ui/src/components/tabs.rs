//! R3-3 标签页（Tabs）规格：标签列表、选中项与指示条度量。
//!
//! 本模块只依赖 std，不引用 gpui_kit；指示条几何由调用方按实际宽度换算。

/// 标签页规格。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabsSpec {
    /// 各标签文案。
    pub labels: Vec<String>,
    /// 当前选中下标。
    pub selected: usize,
}

impl TabsSpec {
    /// 由标签序列新建；默认选中第 0 项（空列表时选中 0，取值需判空）。
    pub fn new(labels: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            labels: labels.into_iter().map(Into::into).collect(),
            selected: 0,
        }
    }

    /// 选中指定下标；越界返回 `false` 且不改选中项。
    pub fn select(&mut self, index: usize) -> bool {
        if index < self.labels.len() {
            self.selected = index;
            true
        } else {
            false
        }
    }

    /// 当前选中标签文案；无标签（空列表）时返回 `None`。
    pub fn selected_label(&self) -> Option<&str> {
        self.labels.get(self.selected).map(String::as_str)
    }

    /// 指示条水平起点：选中项下标 × 单标签宽度（px）。
    pub fn indicator_x(&self, tab_width: f32) -> f32 {
        self.selected as f32 * tab_width
    }

    /// 某下标是否为当前选中项。
    pub fn is_selected(&self, index: usize) -> bool {
        self.selected == index
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_empty_and_multi_labels() {
        let empty = TabsSpec::new(Vec::<String>::new());
        assert_eq!(empty.labels, Vec::<String>::new());
        assert_eq!(empty.selected_label(), None);
        assert_eq!(empty.selected, 0);

        let tabs = TabsSpec::new(["显示与行为", "颜色与背景", "翻译与注音"]);
        assert_eq!(tabs.labels.len(), 3);
        assert_eq!(tabs.selected, 0);
        assert_eq!(tabs.selected_label(), Some("显示与行为"));
        assert!(tabs.is_selected(0));
        assert!(!tabs.is_selected(1));
    }

    #[test]
    fn select_rejects_out_of_range() {
        let mut tabs = TabsSpec::new(["A", "B", "C"]);
        assert!(tabs.select(2));
        assert_eq!(tabs.selected, 2);
        assert_eq!(tabs.selected_label(), Some("C"));
        assert!(!tabs.select(3));
        assert_eq!(tabs.selected, 2);
        assert!(!tabs.select(99));
        assert_eq!(tabs.selected, 2);
    }

    #[test]
    fn indicator_x_follows_selection() {
        let mut tabs = TabsSpec::new(["A", "B", "C"]);
        assert_eq!(tabs.indicator_x(120.0), 0.0);
        tabs.select(1);
        assert_eq!(tabs.indicator_x(120.0), 120.0);
        tabs.select(2);
        assert_eq!(tabs.indicator_x(120.0), 240.0);
    }

    #[test]
    fn empty_tabs_selected_label_is_none() {
        let mut tabs = TabsSpec::new(Vec::<&str>::new());
        assert_eq!(tabs.selected_label(), None);
        assert!(!tabs.select(0));
        assert_eq!(tabs.selected_label(), None);
    }
}
