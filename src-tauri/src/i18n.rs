//! Shared UI locale state synced from the frontend via `set_app_locale`.
//! Defaults to Simplified Chinese so CLI and existing tests remain unchanged.
use std::sync::atomic::{AtomicBool, Ordering};

static ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn is_english_tag(locale: &str) -> bool {
    let trimmed = locale.trim();
    trimmed.eq_ignore_ascii_case("en")
        || trimmed.to_ascii_lowercase().starts_with("en-")
        || trimmed.to_ascii_lowercase().starts_with("en_")
}

pub fn set_locale(locale: &str) {
    ENGLISH.store(is_english_tag(locale), Ordering::Relaxed);
}

pub fn is_en() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

pub fn tr(zh: &'static str, en: &'static str) -> &'static str {
    if is_en() {
        en
    } else {
        zh
    }
}

pub fn tr_owned(zh: impl Into<String>, en: impl Into<String>) -> String {
    if is_en() {
        en.into()
    } else {
        zh.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_english_and_chinese_locale_tags() {
        assert!(is_english_tag("en"));
        assert!(is_english_tag("en-US"));
        assert!(is_english_tag("EN_GB"));
        assert!(!is_english_tag("zh-CN"));
        assert!(!is_english_tag("zh"));
        assert!(!is_english_tag(""));
    }
}
