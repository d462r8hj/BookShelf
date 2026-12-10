//! English and German texts for the desktop apps, generated from the Android resources.

use std::collections::HashMap;
use std::sync::OnceLock;

static TABLE: OnceLock<HashMap<String, HashMap<String, String>>> = OnceLock::new();
static LANGUAGE: OnceLock<String> = OnceLock::new();

fn table() -> &'static HashMap<String, HashMap<String, String>> {
    TABLE.get_or_init(|| {
        serde_json::from_str(include_str!("strings.json")).expect("valid strings.json")
    })
}

/// "de" when the system language is German, otherwise "en".
pub fn system_language() -> String {
    for var in ["LC_ALL", "LC_MESSAGES", "LANGUAGE", "LANG"] {
        if let Ok(value) = std::env::var(var)
            && !value.is_empty()
        {
            return if value.to_lowercase().starts_with("de") {
                "de".into()
            } else {
                "en".into()
            };
        }
    }
    "en".into()
}

/// Sets the language once; later calls are ignored.
pub fn set_language(language: &str) {
    let _ = LANGUAGE.set(if language.to_lowercase().starts_with("de") {
        "de".into()
    } else {
        "en".into()
    });
}

pub fn language() -> &'static str {
    LANGUAGE.get_or_init(system_language)
}

/// The text for `key`; Android-style `%1$s` / `%1$d` / `%d` / `%%` placeholders are filled with `args`.
pub fn tr(key: &str, args: &[&str]) -> String {
    let template = table()
        .get(key)
        .and_then(|t| t.get(language()).or_else(|| t.get("en")))
        .cloned()
        .unwrap_or_else(|| key.to_string());
    format(&template, args)
}

pub fn plural(key: &str, count: i64) -> String {
    let form = if count == 1 { "one" } else { "other" };
    tr(&format!("{key}_{form}"), &[&count.to_string()])
}

fn format(template: &str, args: &[&str]) -> String {
    let mut out = String::new();
    let mut chars = template.chars().peekable();
    let mut next = 0;
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        if chars.peek() == Some(&'%') {
            chars.next();
            out.push('%');
            continue;
        }
        let mut spec = String::new();
        while let Some(&d) = chars.peek() {
            spec.push(d);
            chars.next();
            if d.is_ascii_alphabetic() {
                break;
            }
        }
        let index = spec
            .split_once('$')
            .and_then(|(n, _)| n.parse::<usize>().ok())
            .map(|n| n - 1)
            .unwrap_or_else(|| {
                next += 1;
                next - 1
            });
        out.push_str(args.get(index).copied().unwrap_or(""));
    }
    out
}

/// All texts of the current language, for the Windows app.
pub fn all() -> HashMap<String, String> {
    table().keys().map(|k| (k.clone(), tr_raw(k))).collect()
}

fn tr_raw(key: &str) -> String {
    table()
        .get(key)
        .and_then(|t| t.get(language()).or_else(|| t.get("en")))
        .cloned()
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(format("%1$s · %2$s", &["A", "B"]), "A · B");
        assert_eq!(format("%1$d%% read", &["5"]), "5% read");
        assert_eq!(format("%d books", &["3"]), "3 books");
        assert!(table().contains_key("book_count_other"));
        assert!(
            table()
                .values()
                .all(|t| t.contains_key("en") && t.contains_key("de"))
        );
    }
}
