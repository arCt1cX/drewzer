//! Lingua dell'app: inglese (base) o italiano.
//! UI Slint: traduzioni `@tr` + translations/it/LC_MESSAGES/drewzer.po.
//! Codice Rust: `t("english", "italiano")` e `tf!("english {x}", "italiano {x}")`.

use std::sync::atomic::{AtomicBool, Ordering};

static IT: AtomicBool = AtomicBool::new(false);

pub fn it() -> bool {
    IT.load(Ordering::Relaxed)
}

pub fn set_it(on: bool) {
    IT.store(on, Ordering::Relaxed);
}

pub fn t(en: &'static str, it: &'static str) -> &'static str {
    if self::it() { it } else { en }
}

#[macro_export]
macro_rules! tf {
    ($en:literal, $it:literal $(, $a:expr)* $(,)?) => {
        if $crate::i18n::it() { format!($it $(, $a)*) } else { format!($en $(, $a)*) }
    };
}

/// Impostazione salvata: "auto" | "en" | "it".
pub fn resolve(setting: &str) -> bool {
    match setting {
        "it" => true,
        "en" => false,
        _ => crate::sys::system_locale().0 == "it",
    }
}
