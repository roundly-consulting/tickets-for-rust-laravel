//! Text helpers: translatable values in the current locale and enum labels.

use package_toolkit_for_rust_laravel::locale;
use translatable_for_rust_laravel::Translations;

/// The value in the current locale, else the fallback locale, else the first one, else "".
pub(crate) fn translated(value: &Translations) -> String {
    let current = locale::current();
    value
        .get(&current)
        .or_else(|| value.get(&locale::fallback()))
        .or_else(|| value.iter().next().map(|(_, text)| text))
        .unwrap_or_default()
        .to_owned()
}

/// Like [`translated`], for an optional value (`None` when absent or empty).
pub(crate) fn translated_option(value: Option<&Translations>) -> Option<String> {
    value.map(translated).filter(|text| !text.is_empty())
}

/// A field key in words with a capital (`order_no` → `Order No`), the PHP `Str::headline`.
pub(crate) fn headline(key: &str) -> String {
    key.split(['_', '-', ' '])
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut chars = word.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_uppercase().collect::<String>() + chars.as_str()
            })
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A validation attribute name: `tickets::validation.attributes.<input>`, else the input.
pub(crate) fn attribute(input: &str) -> String {
    let key = format!("tickets::validation.attributes.{input}");
    if package_toolkit_for_rust_laravel::translation::has(&key) {
        package_toolkit_for_rust_laravel::translation::trans(&key)
    } else {
        input.to_owned()
    }
}
