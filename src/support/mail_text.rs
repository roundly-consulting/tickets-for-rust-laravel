//! Text that goes into a Markdown mail (the PHP twin's `MailText`).

/// The most characters of a message a mail quotes.
pub const EXCERPT: usize = 1000;

/// `text` with every Markdown control character backslash-escaped.
#[must_use]
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(
            c,
            '\\' | '`' | '*' | '_' | '[' | ']' | '(' | ')' | '#' | '!' | '~' | '|' | '{' | '}'
        ) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// The plain text of [`escape`]d `text`: each backslash before a Markdown control character
/// dropped (the exact inverse of [`escape`]).
#[must_use]
pub fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\'
            && let Some(&next) = chars.peek()
            && matches!(
                next,
                '\\' | '`' | '*' | '_' | '[' | ']' | '(' | ')' | '#' | '!' | '~' | '|' | '{' | '}'
            )
        {
            out.push(next);
            chars.next();
            continue;
        }
        out.push(c);
    }
    out
}

/// `text` trimmed, cut to [`EXCERPT`] characters (`...` appended, as `Str::limit`), escaped.
#[must_use]
pub fn excerpt(text: &str) -> String {
    escape(&limit(text.trim(), EXCERPT))
}

/// `Str::limit($text, $limit)`: the first `limit` characters, right-trimmed, then `...`.
#[must_use]
pub fn limit(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    let cut: String = text.chars().take(limit).collect();
    format!("{}...", cut.trim_end())
}

/// `text` on one line: each run of control characters (line breaks, tabs) becomes one space, as
/// a mail header can't carry them. Stored text keeps them.
#[must_use]
pub fn one_line(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut gap = false;
    for c in text.chars() {
        if c.is_control() {
            if !gap {
                out.push(' ');
            }
            gap = true;
        } else {
            out.push(c);
            gap = false;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The PHP twin's `MailText` rules, from the shared text fixture.
    #[test]
    fn the_mail_text_matches_the_php_twin() {
        let golden: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/goldens/contract/text.json")).unwrap_or_default();
        for (text, escaped) in golden["mail_escape"].as_object().into_iter().flatten() {
            assert_eq!(escape(text), escaped.as_str().unwrap_or_default(), "{text}");
            assert_eq!(&unescape(&escape(text)), text);
        }
        let excerpts = &golden["mail_excerpt"];
        assert_eq!(excerpt("Short reply."), excerpts["short"].as_str().unwrap_or_default());
        assert_eq!(
            excerpt(&"word ".repeat(300)),
            excerpts["long"].as_str().unwrap_or_default()
        );
        assert_eq!(
            excerpt("**Fix** [here](x)"),
            excerpts["markdown"].as_str().unwrap_or_default()
        );
    }
}
