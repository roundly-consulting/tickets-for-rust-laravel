//! Custom field values against their type and the PHP rule subset (`fields.allowed_rules`).

// Integer host keys and ticket ids; `tests/string_keys.rs` covers the `uuid-keys` / `ulid-keys` /
// `uuid-ids` / `ulid-ids` builds.
#![cfg(not(any(
    feature = "uuid-keys",
    feature = "ulid-keys",
    feature = "uuid-ids",
    feature = "ulid-ids"
)))]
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

#[laravel::test(app = common::create)]
async fn a_field_in_use_keeps_its_type_encryption_and_used_options(app: Application) -> laravel::Result<()> {
    use tickets_for_rust_laravel::data::UpdateField;
    let _ = &app;
    let ada = common::user("Ada", true).await?;
    let color = tickets()
        .fields()
        .make("color", FieldType::Select)
        .options([("red", "Red"), ("blue", "Blue"), ("green", "Green")])
        .define()
        .await?;
    let sizes = tickets()
        .fields()
        .make("sizes", FieldType::Multiselect)
        .options([("s", "S"), ("m", "M")])
        .define()
        .await?;
    let note = tickets().fields().make("note", FieldType::Text).define().await?;
    let spare = tickets().fields().make("spare", FieldType::Text).define().await?;
    tickets()
        .make()
        .subject("Used")
        .requester(r(&ada))
        .fields([("color", json!("red")), ("sizes", json!(["s"])), ("note", json!("x"))])
        .as_system()
        .create()
        .await?;

    let update = |change: fn(&mut UpdateField)| {
        let mut data = UpdateField::default();
        change(&mut data);
        data
    };
    let locked = |result: Result<_, TicketsError>| match result {
        Err(TicketsError::FieldLocked { kind, options, .. }) => format!("{kind}:{}", options.join(",")),
        other => format!("{other:?}"),
    };
    assert_eq!(
        locked(
            tickets()
                .fields()
                .update(&note, update(|d| d.kind = Some(FieldType::Number)))
                .await
        ),
        "type:"
    );
    assert_eq!(
        locked(
            tickets()
                .fields()
                .update(&note, update(|d| d.encrypted = Some(true)))
                .await
        ),
        "encryption:"
    );
    assert_eq!(
        locked(
            tickets()
                .fields()
                .update(
                    &color,
                    update(|d| d.options = Some(vec![("blue".into(), "Blue".into())]))
                )
                .await
        ),
        "options:red"
    );
    assert_eq!(
        locked(
            tickets()
                .fields()
                .update(&sizes, update(|d| d.options = Some(vec![("s".into(), "S".into())])))
                .await
        ),
        "options:m"
    );
    // Dropping an unused option, and every other setting, is fine.
    let color = tickets()
        .fields()
        .update(
            &color,
            update(|d| {
                d.options = Some(vec![("red".into(), "Red".into()), ("blue".into(), "Blue".into())]);
                d.label = Some("Colour".into());
                d.help = Some(Some("Pick one".into()));
                d.rules = Some(Vec::new());
                d.required = Some(true);
                d.default = Some(Some(json!("red")));
                d.requester_visible = Some(false);
                d.requester_editable = Some(true);
                d.position = Some(3);
                d.active = Some(true);
            }),
        )
        .await?;
    assert_eq!(color.option_list().len(), 2);
    assert!(color.required && !color.requester_visible && color.position == 3);
    // An unused field changes type and encryption freely.
    let spare = tickets()
        .fields()
        .update(
            &spare,
            update(|d| {
                d.kind = Some(FieldType::Select);
                d.options = Some(vec![("a".into(), "A".into())]);
                d.encrypted = Some(true);
                d.rules = Some(vec!["max:3".into()]);
            }),
        )
        .await?;
    assert_eq!(spare.kind, FieldType::Select);
    assert!(spare.encrypted);
    Ok(())
}
