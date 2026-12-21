//! dirs-sys 的 XDG 目录解析只需要可选值的相等比较。
#![forbid(unsafe_code)]

pub trait OptionExt<T> {
    fn contains(&self, needle: &T) -> bool;
}

impl<T: PartialEq> OptionExt<T> for Option<T> {
    fn contains(&self, needle: &T) -> bool {
        self.as_ref() == Some(needle)
    }
}

#[test]
fn matches_only_present_equal_values() {
    assert!(Some("HOME").contains(&"HOME"));
    assert!(!Some("OTHER").contains(&"HOME"));
    assert!(!None.contains(&"HOME"));
}
