//! Laravel rule strings (`required`, `max:255`, `regex:/^SN-/`) as Laravel Rust validation
//! rules, for the rules a host configures (guest fields) or a field definition carries.

use laravel::validation::{Field, Rule, RuleError, ValidationRule};
use serde_json::Value;

/// The value types Laravel's type rules check, with their messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TypeCheck {
    Integer,
    Numeric,
    Boolean,
    Array,
    Date,
}

/// Laravel's type rule, checked against the submitted JSON value.
pub(crate) struct TypeRule {
    pub check: TypeCheck,
    pub value: Value,
}

fn is_numeric_text(text: &str) -> bool {
    let trimmed = text.trim_start();
    !trimmed.is_empty() && trimmed.trim_end() == trimmed && trimmed.parse::<f64>().is_ok_and(f64::is_finite)
}

impl TypeRule {
    // One arm per PHP type check, kept apart to read like the rule table.
    #[allow(clippy::match_same_arms)]
    fn passes(&self) -> bool {
        match (self.check, &self.value) {
            (_, Value::Null) => true,
            (TypeCheck::Integer, Value::Number(number)) => {
                number.is_i64() || number.is_u64() || number.as_f64().is_some_and(|f| f.fract() == 0.0)
            }
            (TypeCheck::Integer, Value::String(text)) => {
                let digits = text.strip_prefix(['-', '+']).unwrap_or(text);
                !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()) && text.parse::<i64>().is_ok()
            }
            (TypeCheck::Integer, Value::Bool(flag)) => *flag,
            (TypeCheck::Numeric, Value::Number(_)) => true,
            (TypeCheck::Numeric, Value::String(text)) => is_numeric_text(text),
            (TypeCheck::Boolean, Value::Bool(_)) => true,
            (TypeCheck::Boolean, Value::Number(number)) => number.as_i64().is_some_and(|n| n == 0 || n == 1),
            (TypeCheck::Boolean, Value::String(text)) => text == "0" || text == "1",
            (TypeCheck::Array, Value::Array(_) | Value::Object(_)) => true,
            (TypeCheck::Date, Value::String(text)) => crate::support::dates::parse(text).is_some(),
            _ => false,
        }
    }

    const fn message(&self) -> &'static str {
        match self.check {
            TypeCheck::Integer => "The :attribute field must be an integer.",
            TypeCheck::Numeric => "The :attribute field must be a number.",
            TypeCheck::Boolean => "The :attribute field must be true or false.",
            TypeCheck::Array => "The :attribute field must be an array.",
            TypeCheck::Date => "The :attribute field must be a valid date.",
        }
    }
}

impl ValidationRule for TypeRule {
    #[allow(clippy::unused_async_trait_impl)]
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        if self.passes() {
            Ok(())
        } else {
            Err(field.reject(self.message()))
        }
    }
}

/// How a `min`/`max`/`between` rule measures: Laravel decides by the type rules beside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Measure {
    Length,
    Number,
    Items,
}

fn measure(rules: &[String]) -> Measure {
    let names: Vec<String> = rules.iter().map(|rule| name_of(rule)).collect();
    if names
        .iter()
        .any(|name| name == "integer" || name == "numeric" || name == "decimal")
    {
        Measure::Number
    } else if names.iter().any(|name| name == "array" || name == "list") {
        Measure::Items
    } else {
        Measure::Length
    }
}

/// The rule names the parser reads.
pub(crate) const KNOWN: [&str; 22] = [
    "required",
    "nullable",
    "string",
    "email",
    "url",
    "integer",
    "numeric",
    "boolean",
    "array",
    "date",
    "min",
    "max",
    "between",
    "digits",
    "digits_between",
    "alpha",
    "alpha_num",
    "alpha_dash",
    "starts_with",
    "ends_with",
    "in",
    "regex",
];

/// A rule's name, lower case (`max:255` → `max`).
pub(crate) fn name_of(rule: &str) -> String {
    rule.split_once(':').map_or(rule, |(name, _)| name).to_lowercase()
}

fn number(text: &str) -> Option<f64> {
    text.trim().parse::<f64>().ok()
}

fn count(text: &str) -> Option<usize> {
    text.trim().parse::<usize>().ok()
}

fn sized(measure: Measure, bound: &str, min: bool) -> Option<Rule> {
    match measure {
        Measure::Length => count(bound).map(|size| {
            if min {
                Rule::min_length(size)
            } else {
                Rule::max_length(size)
            }
        }),
        Measure::Items => count(bound).map(|size| {
            if min {
                Rule::min_items(size)
            } else {
                Rule::max_items(size)
            }
        }),
        Measure::Number => number(bound).map(|size| {
            if min {
                Rule::min_value(size)
            } else {
                Rule::max_value(size)
            }
        }),
    }
}

/// One parsed rule list: the rules, whether `required` was among them, whether the value may be
/// null, and the rules that could not be read (an unknown name, a bad bound, a pattern Rust's
/// regex can't compile).
#[derive(Default)]
pub(crate) struct Parsed {
    pub rules: Vec<Rule>,
    pub required: bool,
    pub nullable: bool,
    pub unsupported: Vec<String>,
}

/// The first rule of `rules` the parser can't enforce, if any (`rules` with the type rules
/// beside them, which decide how `min`/`max` measure).
pub(crate) fn unsupported(rules: &[String]) -> Option<String> {
    parse(rules, &Value::Null).unsupported.into_iter().next()
}

/// A rule that can't be enforced refuses every value (fail closed, never skipped).
struct Unenforceable;

impl ValidationRule for Unenforceable {
    #[allow(clippy::unused_async_trait_impl)]
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        Err(field.reject("The :attribute field is invalid."))
    }
}

/// Parses Laravel rule strings for `value` (the submitted JSON, for the type rules). A rule it
/// can't read is listed in [`Parsed::unsupported`] and refuses every value.
pub(crate) fn parse(rules: &[String], value: &Value) -> Parsed {
    let measure = measure(rules);
    let mut parsed = Parsed::default();
    for rule in rules {
        let name = name_of(rule);
        let parameters = rule.split_once(':').map(|(_, rest)| rest);
        let list = || {
            parameters
                .unwrap_or_default()
                .split(',')
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        let made = match name.as_str() {
            "required" => {
                parsed.required = true;
                Some(Rule::required())
            }
            "nullable" => {
                parsed.nullable = true;
                None
            }
            "string" => Some(Rule::string()),
            "email" => Some(Rule::email()),
            "url" => Some(Rule::url(["http", "https"])),
            "integer" => Some(Rule::custom(TypeRule {
                check: TypeCheck::Integer,
                value: value.clone(),
            })),
            "numeric" => Some(Rule::custom(TypeRule {
                check: TypeCheck::Numeric,
                value: value.clone(),
            })),
            "boolean" => Some(Rule::custom(TypeRule {
                check: TypeCheck::Boolean,
                value: value.clone(),
            })),
            "array" => Some(Rule::custom(TypeRule {
                check: TypeCheck::Array,
                value: value.clone(),
            })),
            "date" => Some(Rule::custom(TypeRule {
                check: TypeCheck::Date,
                value: value.clone(),
            })),
            "min" => parameters.and_then(|bound| sized(measure, bound, true)),
            "max" => parameters.and_then(|bound| sized(measure, bound, false)),
            "between" => {
                let bounds = list();
                match (bounds.first(), bounds.get(1)) {
                    (Some(low), Some(high)) => {
                        if measure == Measure::Number {
                            number(low).zip(number(high)).map(|(l, h)| Rule::between(l, h))
                        } else {
                            match (sized(measure, low, true), sized(measure, high, false)) {
                                (Some(low), Some(high)) => {
                                    parsed.rules.push(low);
                                    Some(high)
                                }
                                _ => None,
                            }
                        }
                    }
                    _ => None,
                }
            }
            "digits" => parameters.and_then(count).map(Rule::digits),
            "digits_between" => {
                let bounds = list();
                bounds
                    .first()
                    .and_then(|low| count(low))
                    .zip(bounds.get(1).and_then(|high| count(high)))
                    .map(|(low, high)| Rule::digits_between(low, high))
            }
            "alpha" => Some(Rule::alpha()),
            "alpha_num" => Some(Rule::alpha_num()),
            "alpha_dash" => Some(Rule::alpha_dash()),
            "starts_with" => Some(Rule::starts_with(list())),
            "ends_with" => Some(Rule::ends_with(list())),
            "in" => Some(Rule::one_of(list())),
            "regex" => parameters
                .and_then(php_regex)
                .and_then(|pattern| Rule::regex(pattern).ok()),
            _ => None,
        };
        match made {
            Some(made) => parsed.rules.push(made),
            None if name == "nullable" => {}
            None => {
                parsed.unsupported.push(rule.clone());
                parsed.rules.push(Rule::custom(Unenforceable));
            }
        }
    }
    parsed
}

/// A PHP `/pattern/flags` regex as a Rust pattern (`(?flags)pattern`), or `None` when it is
/// not delimited or uses a flag Rust has no form of.
pub(crate) fn php_regex(pattern: &str) -> Option<String> {
    let delimiter = pattern.chars().next()?;
    if !matches!(delimiter, '/' | '#' | '~' | '%') {
        return None;
    }
    let end = pattern.rfind(delimiter)?;
    if end == 0 {
        return None;
    }
    let body = pattern.get(delimiter.len_utf8()..end)?;
    let flags = pattern.get(end + delimiter.len_utf8()..)?;
    let mut rust = String::new();
    let mut anchored = false;
    for flag in flags.chars() {
        match flag {
            'i' | 'm' | 's' | 'x' => rust.push(flag),
            'u' | 'D' => {}
            'U' => rust.push('U'),
            // PCRE's anchored flag: the match must start at the subject's start.
            'A' => anchored = true,
            _ => return None,
        }
    }
    let body = if anchored {
        format!("\\A(?:{body})")
    } else {
        body.to_owned()
    };
    let compiled = if rust.is_empty() {
        body
    } else {
        format!("(?{rust}){body}")
    };
    regex::Regex::new(&compiled).ok().map(|_| compiled)
}
