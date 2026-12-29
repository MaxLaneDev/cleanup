use objc2_foundation::NSLocale;
use std::sync::LazyLock;

#[path = "../locales/ru.rs"]
pub(crate) mod ru;

fn prefers_russian(languages: impl IntoIterator<Item = impl AsRef<str>>) -> bool {
    for tag in languages {
        let language = tag.as_ref().split(['-', '_']).next().unwrap_or_default();
        if language.eq_ignore_ascii_case("ru") {
            return true;
        }
        if language.eq_ignore_ascii_case("en") {
            return false;
        }
    }
    false
}

pub fn russian() -> bool {
    static RUSSIAN: LazyLock<bool> = LazyLock::new(|| {
        prefers_russian(
            NSLocale::preferredLanguages()
                .iter()
                .map(|tag| tag.to_string()),
        )
    });
    *RUSSIAN
}

pub fn tr(english: &'static str) -> &'static str {
    if russian() {
        ru::translate(english)
    } else {
        english
    }
}

// Keep both format strings visible to the compiler so it checks their arguments.
macro_rules! trf {
    ($english:tt, $($args:tt)+) => {
        if $crate::i18n::russian() {
            format!($crate::i18n::ru::template!($english), $($args)+)
        } else {
            format!($english, $($args)+)
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_first_supported_language_and_falls_back_to_english() {
        assert!(prefers_russian(["fr-FR", "ru-RU", "en-US"]));
        assert!(prefers_russian(["RU_KZ"]));
        assert!(!prefers_russian(["en-GB", "ru"]));
        assert!(!prefers_russian(["ja-JP", "fr"]));
        assert!(!prefers_russian(["rue", "en"]));
        assert!(!prefers_russian([] as [&str; 0]));
    }
}
