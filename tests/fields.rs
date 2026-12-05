//! Custom field values against their type and the PHP rule subset (`fields.allowed_rules`).

#![allow(clippy::too_many_lines, clippy::type_complexity)]

mod common;

use laravel::testing::prelude::*;
use serde_json::{Value, json};
use tickets_for_rust_laravel::enums::FieldType;
use tickets_for_rust_laravel::{TicketsError, tickets};

use common::r;

async fn define(key: &str, kind: FieldType, rules: &[&str]) -> laravel::Result<()> {
    let mut field = tickets().fields().make(key, kind).rules(rules.iter().copied());
    if matches!(kind, FieldType::Select | FieldType::Multiselect) {
        field = field.options([("red", "Red"), ("blue", "Blue")]);
    }
    field.define().await?;
    Ok(())
}

#[laravel::test(app = common::create)]
async fn values_follow_their_type_and_rules(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ada = common::user("Ada", true).await?;
    let fields: [(&str, FieldType, &[&str], Vec<Value>, Vec<Value>); 14] = [
        (
            "code",
            FieldType::Text,
            &["between:2,4", "alpha"],
            vec![json!("ABC")],
            vec![json!("A"), json!("AB1")],
        ),
        (
            "slug",
            FieldType::Text,
            &["alpha_dash", "starts_with:x-,y-", "ends_with:-z"],
            vec![json!("x-a-z")],
            vec![json!("q-a-z"), json!("x-a"), json!("x a-z")],
        ),
        (
            "pin",
            FieldType::Text,
            &["digits:4"],
            vec![json!("1234")],
            vec![json!("12a4"), json!("123")],
        ),
        (
            "ext",
            FieldType::Text,
            &["digits_between:2,3"],
            vec![json!("12")],
            vec![json!("1")],
        ),
        (
            "nick",
            FieldType::Text,
            &["alpha_num", "min:2", "max:5"],
            vec![json!("ab12")],
            vec![json!("ab_1"), json!("abcdef")],
        ),
        (
            "sku",
            FieldType::Text,
            &["regex:/^SK-\\d+$/i"],
            vec![json!("sk-12")],
            vec![json!("SK-x")],
        ),
        (
            "qty",
            FieldType::Number,
            &["min:1", "max:10"],
            vec![json!(5)],
            vec![json!(0), json!("abc"), json!(1.5)],
        ),
        (
            "ratio",
            FieldType::Decimal,
            &["between:0,1"],
            vec![json!(0.5)],
            vec![json!(2), json!("half")],
        ),
        (
            "mail",
            FieldType::Email,
            &[],
            vec![json!("a@b.test")],
            vec![json!("nope")],
        ),
        (
            "site",
            FieldType::Url,
            &[],
            vec![json!("https://x.test")],
            vec![json!("not a url")],
        ),
        (
            "flag",
            FieldType::Boolean,
            &[],
            vec![json!(true), json!(false)],
            vec![json!("maybe")],
        ),
        (
            "when",
            FieldType::Date,
            &[],
            vec![json!("2026-01-05")],
            vec![json!("tomorrow")],
        ),
        (
            "color",
            FieldType::Select,
            &[],
            vec![json!("red")],
            vec![json!("green")],
        ),
        (
            "colors",
            FieldType::Multiselect,
            &["max:2"],
            vec![json!(["red", "blue"])],
            vec![json!(["green"]), json!("red")],
        ),
    ];
    for (key, kind, rules, _, _) in &fields {
        define(key, *kind, rules).await?;
    }
    let ticket = tickets()
        .make()
        .subject("Fields")
        .requester(r(&ada))
        .as_system()
        .create()
        .await?;
    let handle = tickets().for_ticket(&ticket).by(Some(r(&ada)));
    let mut accepted = Vec::new();
    let mut refused = Vec::new();
    for (key, _, _, good, bad) in fields {
        for value in good {
            if handle.fields().set(key, value.clone()).await.is_err() {
                refused.push(format!("{key}={value}"));
            }
        }
        for value in bad {
            match handle.fields().set(key, value.clone()).await {
                Err(TicketsError::Validation(_)) => {}
                other => accepted.push(format!("{key}={value} -> {other:?}")),
            }
        }
    }
    assert!(refused.is_empty(), "valid values refused: {refused:?}");
    assert!(accepted.is_empty(), "invalid values accepted: {accepted:?}");
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_rule_outside_the_allowed_list_is_refused(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let refused = tickets()
        .fields()
        .make("secret", FieldType::Text)
        .rules(["exists:users,id"])
        .define()
        .await;
    assert!(refused.is_err());
    let unknown = tickets().fields().find_by_key("secret", None).await?;
    assert!(unknown.is_none());
    Ok(())
}
