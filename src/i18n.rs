//! Interface language (English by default, switchable live to French).
//!
//! Kept in an atomic like the active colour theme (`theme.rs`), so `Display`
//! implementations and view helpers read it without threading a parameter
//! through every call.

use std::sync::atomic::{AtomicU8, Ordering};

/// Supported UI languages. English is the default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Lang {
    #[default]
    En,
    Fr,
}

impl Lang {
    pub const ALL: [Lang; 2] = [Lang::En, Lang::Fr];

    /// Value written to `settings.ini`.
    pub fn key(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Fr => "fr",
        }
    }

    pub fn from_key(key: &str) -> Option<Lang> {
        match key.trim().to_ascii_lowercase().as_str() {
            "en" | "english" => Some(Lang::En),
            "fr" | "french" | "français" | "francais" => Some(Lang::Fr),
            _ => None,
        }
    }

    /// Short uppercase code shown in the status bar toggle.
    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "EN",
            Lang::Fr => "FR",
        }
    }

    /// Native name of this language.
    pub fn native_name(self) -> &'static str {
        match self {
            Lang::En => "English",
            Lang::Fr => "Français",
        }
    }

    /// The other language, for a one-click toggle.
    pub fn toggle(self) -> Lang {
        match self {
            Lang::En => Lang::Fr,
            Lang::Fr => Lang::En,
        }
    }
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn set_lang(lang: Lang) {
    let idx = match lang {
        Lang::En => 0,
        Lang::Fr => 1,
    };
    CURRENT.store(idx, Ordering::Relaxed);
}

pub fn lang() -> Lang {
    match CURRENT.load(Ordering::Relaxed) {
        1 => Lang::Fr,
        _ => Lang::En,
    }
}

pub fn is_fr() -> bool {
    lang() == Lang::Fr
}

/// Returns `en` when English is active, `fr` when French is active.
#[inline]
pub fn tr(en: &'static str, fr: &'static str) -> &'static str {
    match lang() {
        Lang::En => en,
        Lang::Fr => fr,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_and_keys() {
        assert_eq!(Lang::default(), Lang::En);
        for l in Lang::ALL {
            assert_eq!(Lang::from_key(l.key()), Some(l));
        }
        assert_eq!(Lang::from_key("EN"), Some(Lang::En));
        assert_eq!(Lang::from_key("français"), Some(Lang::Fr));
        assert_eq!(Lang::from_key("de"), None);
        assert_eq!(Lang::En.toggle(), Lang::Fr);
        assert_eq!(Lang::Fr.toggle(), Lang::En);
        assert_eq!(Lang::En.code(), "EN");
        assert_eq!(Lang::Fr.code(), "FR");
    }
}
