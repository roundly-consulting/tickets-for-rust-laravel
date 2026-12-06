//! Request input as the PHP form requests validate it: Laravel rule strings per key, Laravel's
//! English messages (or the application's `validation.<rule>` lines), names from
//! `tickets::validation.attributes`.

use std::collections::{HashMap, HashSet};

use indexmap::IndexMap;
use laravel::http::Request;

use package_toolkit_for_rust_laravel::translation;
use serde_json::{Map, Value};

use crate::data::Text;
use crate::error::{FieldErrors, TicketsError, message as package_message};

/// The rules that apply to a missing value too.
const IMPLICIT: [&str; 6] = [
    "required",
    "present",
    "accepted",
    "required_with",
    "required_without",
    "required_if",
];

/// One request's input and the errors found in it.
pub(crate) struct Input {
    values: Map<String, Value>,
    errors: FieldErrors,
    duplicates: HashMap<String, HashSet<String>>,
}

/// Stands for a dot inside an input map key while the key is part of a dotted path (Laravel's
/// `Validator::$dotPlaceholder`): `options: {"1.5": …}` is checked as one key, not two.
const DOT: &str = "\u{0}dot\u{0}";

/// A key path as shown in errors and messages (its escaped dots back as dots).
fn shown(key: &str) -> String {
    key.replace(DOT, ".")
}

fn attribute(field: &str) -> String {
    let wildcard: String = field
        .split('.')
        .map(|part| {
            if part.bytes().all(|byte| byte.is_ascii_digit()) || part.contains(DOT) {
                "*"
            } else {
                part
            }
        })
        .collect::<Vec<_>>()
        .join(".");
    for key in [field, wildcard.as_str()] {
        let lookup = format!("tickets::validation.attributes.{key}");
        if translation::has(&lookup) {
            return translation::trans(&lookup);
        }
    }
    shown(field).replace('_', " ")
}

fn template(rule: &str) -> &'static str {
    match rule {
        "required" => "The :attribute field is required.",
        "required_with" => "The :attribute field is required when :values is present.",
        "required_without" => "The :attribute field is required when :values is not present.",
        "required_if" => "The :attribute field is required when :other is :value.",
        "prohibits" => "The :attribute field prohibits :other from being present.",
        "present" => "The :attribute field must be present.",
        "accepted" => "The :attribute field must be accepted.",
        "string" => "The :attribute field must be a string.",
        "array" => "The :attribute field must be an array.",
        "integer" => "The :attribute field must be an integer.",
        "boolean" => "The :attribute field must be true or false.",
        "date" => "The :attribute field must be a valid date.",
        "after" => "The :attribute field must be a date after :date.",
        "regex" => "The :attribute field format is invalid.",
        "distinct" => "The :attribute field has a duplicate value.",
        "max.string" => "The :attribute field must not be greater than :max characters.",
        "max.numeric" => "The :attribute field must not be greater than :max.",
        "max.array" => "The :attribute field must not have more than :max items.",
        "min.string" => "The :attribute field must be at least :min characters.",
        "min.numeric" => "The :attribute field must be at least :min.",
        "min.array" => "The :attribute field must have at least :min items.",
        _ => "The selected :attribute is invalid.",
    }
}

fn fill(template: &str, replace: &[(&str, String)]) -> String {
    let mut ordered = replace.to_vec();
    // Longer names first, so `:attribute` never eats `:attributes`.
    ordered.sort_by_key(|(name, _)| std::cmp::Reverse(name.len()));
    let mut text = template.to_owned();
    for (name, value) in ordered {
        text = text.replace(&format!(":{name}"), &value);
    }
    text
}

/// The message of `rule` for `field`: the application's `validation.<rule>` line when it has
/// one, else Laravel's English one.
fn message(rule: &str, field: &str, replace: &[(&str, String)]) -> String {
    let mut all: Vec<(&str, String)> = vec![("attribute", attribute(field))];
    all.extend_from_slice(replace);
    let key = format!("validation.{rule}");
    if translation::has(&key) {
        let pairs: Vec<(&str, &str)> = all.iter().map(|(name, value)| (*name, value.as_str())).collect();
        return translation::trans_with(&key, &pairs);
    }
    fill(template(rule), &all)
}

/// Trims every string and turns an empty one into `null` (Laravel's `TrimStrings` and
/// `ConvertEmptyStringsToNull` middleware).
fn normalize(value: Value) -> Value {
    match value {
        Value::String(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                Value::Null
            } else {
                Value::String(trimmed.to_owned())
            }
        }
        Value::Array(items) => Value::Array(items.into_iter().map(normalize).collect()),
        Value::Object(map) => Value::Object(map.into_iter().map(|(key, value)| (key, normalize(value))).collect()),
        other => other,
    }
}

/// The query string as PHP reads it: `a[b]=c` and `a[]=c` nest, at most 1000 parameters and
/// 64 levels deep (query-builder's bounded `parse_str`, so no key can overflow the stack).
pub(crate) fn query_values(raw: &str) -> Map<String, Value> {
    query_builder_for_rust_laravel::query_string::parse(raw)
}

/// A value as Laravel's `integer` rule (`FILTER_VALIDATE_INT`) reads it.
pub(crate) fn integer(value: &Value) -> Option<i64> {
    match value {
        Value::Number(number) => number.as_i64(),
        Value::String(text) => {
            // FILTER_VALIDATE_INT: blanks around, an optional sign, no leading zero.
            let text = text.trim_matches([' ', '\t', '\n', '\r', '\x0b', '\0']);
            let digits = text.strip_prefix(['-', '+']).unwrap_or(text);
            (!digits.is_empty()
                && digits.bytes().all(|byte| byte.is_ascii_digit())
                && (digits == "0" || !digits.starts_with('0')))
            .then(|| text.parse().ok())
            .flatten()
        }
        _ => None,
    }
}

/// A value as Laravel's `boolean` rule reads it.
pub(crate) fn boolean(value: &Value) -> Option<bool> {
    match value {
        Value::Bool(flag) => Some(*flag),
        Value::Number(number) => match number.as_i64() {
            Some(0) => Some(false),
            Some(1) => Some(true),
            _ => None,
        },
        Value::String(text) => match text.as_str() {
            "0" | "false" => Some(false),
            "1" | "true" => Some(true),
            _ => None,
        },
        _ => None,
    }
}

fn numeric(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse::<f64>().ok().filter(|number| number.is_finite()),
        _ => None,
    }
}

fn is_filled(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Array(items)) => !items.is_empty(),
        Some(Value::Object(map)) => !map.is_empty(),
        Some(Value::String(text)) => !text.trim().is_empty(),
        Some(_) => true,
    }
}

fn plain(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn is_locale(locale: &str) -> bool {
    let (language, region) = match locale.find(['_', '-']) {
        Some(at) => (&locale[..at], Some(&locale[at + 1..])),
        None => (locale, None),
    };
    (2..=3).contains(&language.len())
        && language.bytes().all(|byte| byte.is_ascii_lowercase())
        && region
            .is_none_or(|region| (2..=4).contains(&region.len()) && region.bytes().all(|b| b.is_ascii_alphabetic()))
}

/// Looks up a dotted path.
fn lookup<'a>(values: &'a Map<String, Value>, path: &str) -> Option<&'a Value> {
    let mut parts = path.split('.');
    let mut current = values.get(parts.next()?)?;
    for part in parts {
        current = match current {
            Value::Object(map) if part.contains(DOT) => map.get(&shown(part))?,
            Value::Object(map) => map.get(part)?,
            Value::Array(items) => items.get(part.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    Some(current)
}

/// The concrete keys a pattern with `*` covers (`tags.*` → `tags.0`, `tags.1`).
fn expand(values: &Map<String, Value>, pattern: &str) -> Vec<String> {
    let Some((head, tail)) = pattern.split_once(".*") else {
        return vec![pattern.to_owned()];
    };
    let indices: Vec<String> = match lookup(values, head) {
        Some(Value::Array(items)) => (0..items.len()).map(|index| index.to_string()).collect(),
        Some(Value::Object(map)) => map.keys().map(|name| name.replace('.', DOT)).collect(),
        _ => return Vec::new(),
    };
    indices
        .into_iter()
        .flat_map(|index| expand(values, &format!("{head}.{index}{tail}")))
        .collect()
}

impl Input {
    /// The input of `request`: its query string, then (unless it is a read) its body.
    pub(crate) fn of(request: &Request) -> Self {
        let mut values = query_values(request.uri().query().unwrap_or_default());
        if !matches!(request.method().as_str(), "GET" | "HEAD") {
            let body: Map<String, Value> = request.parse().unwrap_or_default();
            values.extend(body);
        }
        Self::new(values)
    }

    /// Input from `values`, normalised as Laravel's middleware do.
    pub(crate) fn new(values: Map<String, Value>) -> Self {
        let values = match normalize(Value::Object(values)) {
            Value::Object(map) => map,
            _ => Map::new(),
        };
        Self {
            values,
            errors: FieldErrors::new(),
            duplicates: HashMap::new(),
        }
    }

    fn fail(&mut self, key: &str, text: String) {
        self.errors.entry(shown(key)).or_default().push(text);
    }

    /// Checks `pattern` (a key, `*` allowed) against Laravel `rules`. The item rules of a list
    /// that already failed (its `max`, say) are skipped: the list's own error answers, and the
    /// work stays bounded by the list's limit, not by the body size.
    pub(crate) fn rules(&mut self, pattern: &str, rules: &[&str]) {
        if let Some((list, _)) = pattern.split_once(".*")
            && self.errors.contains_key(list)
        {
            return;
        }
        for key in expand(&self.values, pattern) {
            self.check(&key, rules);
        }
    }

    /// The values that occur more than once in the list at `parent`, counted once per list.
    fn duplicates(&mut self, parent: &str) -> &HashSet<String> {
        if !self.duplicates.contains_key(parent) {
            let mut seen = HashSet::new();
            let mut twice = HashSet::new();
            if let Some(Value::Array(items)) = lookup(&self.values, parent) {
                for item in items {
                    let item = item.to_string();
                    if !seen.insert(item.clone()) {
                        twice.insert(item);
                    }
                }
            }
            self.duplicates.insert(parent.to_owned(), twice);
        }
        self.duplicates.entry(parent.to_owned()).or_default()
    }

    // One arm per Laravel rule this package's requests use.
    #[allow(clippy::too_many_lines)]
    fn check(&mut self, key: &str, rules: &[&str]) {
        let value = lookup(&self.values, key).cloned();
        let present = value.is_some();
        if rules.contains(&"sometimes") && !present {
            return;
        }
        let nullable = rules.contains(&"nullable");
        let measure = if rules.iter().any(|rule| rule.starts_with("array")) {
            "array"
        } else if rules.contains(&"integer") || rules.contains(&"numeric") {
            "numeric"
        } else {
            "string"
        };
        for rule in rules {
            let (name, parameter) = rule.split_once(':').unwrap_or((rule, ""));
            let implicit = IMPLICIT.contains(&name);
            if !implicit && (!present || (nullable && matches!(value, Some(Value::Null)))) {
                continue;
            }
            let current = value.clone().unwrap_or(Value::Null);
            let failed: Option<String> = match name {
                "required" => (!is_filled(value.as_ref())).then(|| message("required", key, &[])),
                "present" => (!present).then(|| message("present", key, &[])),
                "accepted" => (present && !matches!(current, Value::Bool(true)) && boolean(&current) != Some(true))
                    .then(|| message("accepted", key, &[])),
                "required_with" => (is_filled(lookup(&self.values, parameter)) && !is_filled(value.as_ref()))
                    .then(|| message("required_with", key, &[("values", attribute(parameter))])),
                "required_without" => (!is_filled(lookup(&self.values, parameter)) && !is_filled(value.as_ref()))
                    .then(|| message("required_without", key, &[("values", attribute(parameter))])),
                "required_if" => {
                    let (other, expected) = parameter.split_once(',').unwrap_or((parameter, ""));
                    let matches = lookup(&self.values, other).is_some_and(|other| plain(other) == expected);
                    (matches && !is_filled(value.as_ref())).then(|| {
                        message(
                            "required_if",
                            key,
                            &[("other", attribute(other)), ("value", expected.to_owned())],
                        )
                    })
                }
                "prohibits" => (is_filled(value.as_ref()) && is_filled(lookup(&self.values, parameter)))
                    .then(|| message("prohibits", key, &[("other", attribute(parameter))])),
                "string" => (!current.is_string()).then(|| message("string", key, &[])),
                "integer" => integer(&current).is_none().then(|| message("integer", key, &[])),
                "boolean" => boolean(&current).is_none().then(|| message("boolean", key, &[])),
                "array" => {
                    let shaped = current.is_array() || current.is_object();
                    let allowed: Vec<&str> = parameter.split(',').filter(|part| !part.is_empty()).collect();
                    let extra = !allowed.is_empty()
                        && current
                            .as_object()
                            .is_some_and(|map| map.keys().any(|name| !allowed.contains(&name.as_str())))
                        || (!allowed.is_empty()
                            && current.is_array()
                            && !current.as_array().is_some_and(Vec::is_empty));
                    (!shaped || extra).then(|| message("array", key, &[]))
                }
                "date" => current
                    .as_str()
                    .and_then(crate::support::dates::parse)
                    .is_none()
                    .then(|| message("date", key, &[])),
                "after" => {
                    let at = current.as_str().and_then(crate::support::dates::parse);
                    at.is_some_and(|at| at <= crate::support::dates::now())
                        .then(|| message("after", key, &[("date", parameter.to_owned())]))
                }
                "max" | "min" => {
                    let bound: f64 = parameter.parse().unwrap_or_default();
                    let size = match (measure, &current) {
                        (_, Value::Array(items)) => Some(f64::from(u32::try_from(items.len()).unwrap_or(u32::MAX))),
                        (_, Value::Object(map)) => Some(f64::from(u32::try_from(map.len()).unwrap_or(u32::MAX))),
                        ("numeric", other) => numeric(other),
                        (_, Value::String(text)) => {
                            Some(f64::from(u32::try_from(text.chars().count()).unwrap_or(u32::MAX)))
                        }
                        _ => None,
                    };
                    let kind = match &current {
                        Value::Array(_) | Value::Object(_) => "array",
                        Value::String(_) if measure != "numeric" => "string",
                        _ => "numeric",
                    };
                    size.is_some_and(|size| if name == "max" { size > bound } else { size < bound })
                        .then(|| message(&format!("{name}.{kind}"), key, &[(name, parameter.to_owned())]))
                }
                "in" => (!parameter.split(',').any(|option| option == plain(&current)) || !current.is_string())
                    .then(|| message("in", key, &[])),
                "regex" => {
                    let pattern = crate::support::rules::php_regex(parameter)
                        .and_then(|pattern| regex::Regex::new(&pattern).ok());
                    let matched = current
                        .as_str()
                        .is_some_and(|text| pattern.as_ref().is_some_and(|pattern| pattern.is_match(text)));
                    (!matched).then(|| message("regex", key, &[]))
                }
                "distinct" => {
                    let (parent, _) = key.rsplit_once('.').unwrap_or((key, ""));
                    let repeated = self.duplicates(parent).contains(&current.to_string());
                    repeated.then(|| message("distinct", key, &[]))
                }
                "key" => {
                    let valid = current.is_i64()
                        || current.is_u64()
                        || current
                            .as_str()
                            .is_some_and(|text| !text.is_empty() && text.chars().count() <= 64);
                    (!valid).then(|| package_message("http.invalid_key", &[("attribute", &attribute(key))]))
                }
                "scalar" => (current.is_array() || current.is_object())
                    .then(|| package_message("http.invalid_value", &[("attribute", &attribute(key))])),
                "translated" => {
                    let valid = match &current {
                        Value::String(_) => true,
                        Value::Object(map) => {
                            !map.is_empty() && map.iter().all(|(locale, text)| is_locale(locale) && text.is_string())
                        }
                        _ => false,
                    };
                    (!valid).then(|| package_message("http.invalid_translations", &[("attribute", &attribute(key))]))
                }
                _ => None,
            };
            if let Some(text) = failed {
                self.fail(key, text);
                if implicit {
                    break;
                }
            }
        }
    }

    /// The input, or the validation failure.
    pub(crate) fn finish(self) -> Result<Self, TicketsError> {
        if self.errors.is_empty() {
            Ok(self)
        } else {
            Err(TicketsError::Validation(self.errors))
        }
    }

    /// Whether the key was sent (even as `null`).
    pub(crate) fn sent(&self, key: &str) -> bool {
        lookup(&self.values, key).is_some()
    }

    /// The raw value at `key`.
    pub(crate) fn value(&self, key: &str) -> Option<&Value> {
        lookup(&self.values, key).filter(|value| !value.is_null())
    }

    /// A string value.
    pub(crate) fn string(&self, key: &str) -> Option<String> {
        self.value(key).and_then(Value::as_str).map(str::to_owned)
    }

    /// An integer value.
    pub(crate) fn integer(&self, key: &str) -> Option<i64> {
        self.value(key).and_then(integer)
    }

    /// A boolean value.
    pub(crate) fn flag(&self, key: &str) -> Option<bool> {
        self.value(key).and_then(boolean)
    }

    /// The strings of a list.
    pub(crate) fn strings(&self, key: &str) -> Vec<String> {
        match self.value(key) {
            Some(Value::Array(items)) => items.iter().filter_map(Value::as_str).map(str::to_owned).collect(),
            Some(Value::Object(map)) => map.values().filter_map(Value::as_str).map(str::to_owned).collect(),
            _ => Vec::new(),
        }
    }

    /// A map value, in its sent order.
    pub(crate) fn map(&self, key: &str) -> IndexMap<String, Value> {
        match self.value(key) {
            Some(Value::Object(map)) => map.iter().map(|(name, value)| (name.clone(), value.clone())).collect(),
            Some(Value::Array(items)) => items
                .iter()
                .enumerate()
                .map(|(index, value)| (index.to_string(), value.clone()))
                .collect(),
            _ => IndexMap::new(),
        }
    }

    /// A `{type, id}` reference.
    pub(crate) fn reference(&self, key: &str) -> Option<(String, String)> {
        let value = self.value(key)?;
        let kind = value.get("type")?.as_str()?.to_owned();
        let id = match value.get("id")? {
            Value::String(text) => text.clone(),
            Value::Number(number) => number.to_string(),
            _ => return None,
        };
        Some((kind, id))
    }

    /// The `{type, id}` references of a list.
    pub(crate) fn references(&self, key: &str) -> Vec<(String, String)> {
        let count = match self.value(key) {
            Some(Value::Array(items)) => items.len(),
            _ => 0,
        };
        (0..count)
            .filter_map(|index| self.reference(&format!("{key}.{index}")))
            .collect()
    }

    /// A text or a map of locale → text.
    pub(crate) fn text(&self, key: &str) -> Option<Text> {
        match self.value(key)? {
            Value::String(text) => Some(Text::Plain(text.clone())),
            Value::Object(map) => Some(Text::Locales(
                map.iter()
                    .map(|(locale, text)| (locale.clone(), text.as_str().unwrap_or_default().to_owned()))
                    .collect(),
            )),
            _ => None,
        }
    }

    /// The `{type, id}` reference rules of `key` (the PHP `morphRules`).
    pub(crate) fn reference_rules(&mut self, key: &str, required: bool) {
        self.rules(key, &[if required { "required" } else { "nullable" }, "array:type,id"]);
        let with = format!("required_with:{key}");
        self.rules(&format!("{key}.type"), &[&with, "string", "max:255"]);
        self.rules(&format!("{key}.id"), &[&with, "key"]);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn query_strings_nest_as_php_reads_them() {
        let values = query_values("filter[status]=open&tags[]=a&tags[]=b&page=2");
        assert_eq!(
            Value::Object(values),
            json!({"filter": {"status": "open"}, "tags": ["a", "b"], "page": "2"})
        );
    }

    #[test]
    fn a_deeply_nested_query_neither_overflows_nor_survives() {
        let values = std::thread::Builder::new()
            .stack_size(256 << 10)
            .spawn(|| query_values(&format!("a{}=1&b=2", "[x]".repeat(100_000))))
            .map(|thread| thread.join().map(Value::Object));
        assert!(matches!(values, Ok(Ok(ref values)) if *values == json!({"b": "2"})));
    }

    #[test]
    fn scalars_read_as_laravel_reads_them() {
        assert_eq!(integer(&json!("12")), Some(12));
        assert_eq!(integer(&json!("1.5")), None);
        // PHP's FILTER_VALIDATE_INT: surrounding blanks and a sign are fine, a leading zero is not.
        for (text, read) in [("+5", Some(5)), ("-0", Some(0)), (" 5\n", Some(5)), ("0", Some(0))] {
            assert_eq!(integer(&json!(text)), read, "{text}");
        }
        for text in ["05", "-05", "00", "", "+", "9223372036854775808"] {
            assert_eq!(integer(&json!(text)), None, "{text}");
        }
        assert_eq!(boolean(&json!("true")), Some(true));
        assert_eq!(boolean(&json!(2)), None);
        assert!(is_locale("en") && is_locale("pt_BR") && !is_locale("EN") && !is_locale("e"));
    }
}
