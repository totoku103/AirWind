//! App-wide language selection, shared by the UI and background streaming tasks.
//! Korean source messages are catalog keys. Missing English entries and invalid
//! format arguments fail at compile time. Pass named format arguments explicitly.
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub enum Language {
    #[serde(rename = "en")]
    English,
    #[default]
    #[serde(rename = "ko", other)]
    Korean,
}

impl Language {
    pub fn select(self, korean: &'static str, english: &'static str) -> &'static str {
        match self {
            Self::Korean => korean,
            Self::English => english,
        }
    }

    pub fn name(self) -> &'static str {
        self.select("한국어", "English")
    }

    pub fn code(self) -> &'static str {
        self.select("ko", "en")
    }

    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "ko" => Some(Self::Korean),
            "en" => Some(Self::English),
            _ => None,
        }
    }
}

static LANGUAGE: AtomicU8 = AtomicU8::new(0);

pub fn language() -> Language {
    if LANGUAGE.load(Ordering::Relaxed) == 1 {
        Language::English
    } else {
        Language::Korean
    }
}

pub fn set_language(language: Language) {
    LANGUAGE.store(u8::from(language == Language::English), Ordering::Relaxed);
}

#[macro_export]
macro_rules! tr {
    (in $language:expr, $source:tt, $($args:tt)+) => {
        match $language {
            $crate::i18n::Language::Korean => format!($source, $($args)+),
            $crate::i18n::Language::English => format!($crate::i18n::english!($source), $($args)+),
        }
    };
    (in $language:expr, $source:tt) => {
        $language.select($source, $crate::i18n::english!($source))
    };
    ($($args:tt)+) => { $crate::tr!(in $crate::i18n::language(), $($args)+) };
}

macro_rules! define_catalog {
    ($($source:tt => $english:literal,)*) => {
        macro_rules! english {
            $(($source) => { $english };)*
        }
        #[cfg(test)]
        const CATALOG: &[(&str, &str)] = &[$(($source, $english)),*];
    };
}

include!("translations.rs");
pub(crate) use english;

#[cfg(test)]
mod tests {
    use super::*;

    fn placeholders(text: &str) -> Vec<&str> {
        let mut result: Vec<_> = text
            .split('{')
            .skip(1)
            .map(|part| part.split('}').next().unwrap())
            .collect();
        result.sort_unstable();
        result
    }

    #[test]
    fn catalog_preserves_format_arguments_and_has_unique_keys() {
        let mut seen = std::collections::HashSet::new();
        for &(korean, english) in CATALOG {
            assert!(seen.insert(korean), "Duplicate message: {korean}");
            assert!(!english.trim().is_empty(), "Missing translation: {korean}");
            assert!(
                !english.chars().any(|c| ('가'..='힣').contains(&c)),
                "Untranslated: {english}"
            );
            assert_eq!(placeholders(korean), placeholders(english), "{korean}");
        }
    }

    #[test]
    fn both_languages_format_signed_offsets_and_nested_errors() {
        assert_eq!(
            crate::tr!(in Language::English, "송신 확인 {ms:+}ms", ms = -1500),
            "Sender confirmed -1500ms"
        );
        assert_eq!(
            crate::tr!(in Language::Korean, "송신 확인 {ms:+}ms", ms = 1500),
            "송신 확인 +1500ms"
        );
        let error = crate::tr!(in Language::English, "TV에 연결할 수 없습니다.");
        assert_eq!(
            crate::tr!(in Language::English, "[오류] {error}", error = error),
            "[Error] Could not connect to the TV."
        );
    }
}
