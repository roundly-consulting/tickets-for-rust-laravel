//! The two key axes of the PHP twin, each chosen at build time because a model's field types
//! can't follow runtime config:
//!
//! - `tickets.key_type` (`TICKETS_KEY_TYPE`): the host models tickets point out at, requesters,
//!   assignees, projects, watchers, link creators, activity actors and a category's project and
//!   default assignee (every `*_id` of a host morph pair). The `uuid-keys` / `ulid-keys` feature.
//!   Lifecycle's actors follow it (`lifecycle.actor_key_type`).
//! - `tickets.primary_key_type` (`TICKETS_PRIMARY_KEY_TYPE`): the tickets' and guests' own keys
//!   and every column pointing at a ticket (`ticket_id`, `related_ticket_id`, `merged_into_id`).
//!   The `uuid-ids` / `ulid-ids` feature. Lifecycle's subjects (`lifecycle.key_type`), attribute
//!   owners (`attributes.key_type`) and comments (`comments.key_type`) follow it.
//!
//! Categories, fields, tags, sequences, watchers, links and activities keep integer ids in every
//! build, as in PHP. One comments setting keys both a comment's subject (the ticket) and its
//! author (a user), and a guest (a ticket key) is stored as a requester (a host key): so with the
//! comments provider or guests in use, both axes must name one type (the boot says so).

use package_toolkit_for_rust_laravel::config::ConfigError;
use package_toolkit_for_rust_laravel::reference::{ModelRef, RefKey};

#[cfg(all(feature = "ulid-keys", feature = "uuid-keys"))]
compile_error!("enable one of the `ulid-keys` and `uuid-keys` features, not both");

#[cfg(all(feature = "ulid-ids", feature = "uuid-ids"))]
compile_error!("enable one of the `ulid-ids` and `uuid-ids` features, not both");

/// A host model's key as the `*_id` columns of its morph pairs store it: an integer, or a ULID /
/// UUID with the `ulid-keys` / `uuid-keys` feature (`TICKETS_KEY_TYPE`).
#[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
pub type HostKey = i64;
/// A host model's key (the `ulid-keys` feature): the framework's `Ulid`, bound and stored lower
/// case.
#[cfg(feature = "ulid-keys")]
pub type HostKey = laravel::str::Ulid;
/// A host model's key (the `uuid-keys` feature).
#[cfg(feature = "uuid-keys")]
pub type HostKey = laravel::str::Uuid;

/// A ticket's or guest's key (`tickets.id`, `ticket_guests.id`, every `ticket_id`): an
/// auto-incrementing integer, or a ULID / version 7 UUID with the `ulid-ids` / `uuid-ids` feature
/// (`TICKETS_PRIMARY_KEY_TYPE`).
#[cfg(not(any(feature = "ulid-ids", feature = "uuid-ids")))]
pub type TicketId = i64;
/// A ticket's or guest's key (the `ulid-ids` feature): the framework's `Ulid`, bound and stored
/// lower case.
#[cfg(feature = "ulid-ids")]
pub type TicketId = laravel::str::Ulid;
/// A ticket's or guest's key (the `uuid-ids` feature).
#[cfg(feature = "uuid-ids")]
pub type TicketId = laravel::str::Uuid;

/// The host key type this build stores (`bigint`, `ulid` or `uuid`): what `TICKETS_KEY_TYPE`
/// must say.
#[must_use]
pub const fn host_key_type() -> &'static str {
    if cfg!(feature = "ulid-keys") {
        "ulid"
    } else if cfg!(feature = "uuid-keys") {
        "uuid"
    } else {
        "bigint"
    }
}

/// The ticket key type this build stores (`bigint`, `ulid` or `uuid`): what
/// `TICKETS_PRIMARY_KEY_TYPE` must say.
#[must_use]
pub const fn primary_key_type() -> &'static str {
    if cfg!(feature = "ulid-ids") {
        "ulid"
    } else if cfg!(feature = "uuid-ids") {
        "uuid"
    } else {
        "bigint"
    }
}

/// A key type in an error message: `integer`, `ULID` or `UUID`.
pub(crate) const fn described(key_type: &str) -> &'static str {
    match key_type.as_bytes() {
        b"ulid" => "ULID",
        b"uuid" => "UUID",
        _ => "integer",
    }
}

/// `key` in its canonical spelling only, so one row never answers to many: an integer as `5` or
/// `"5"` (never `"05"`, `"+5"` or `" 5"`), a UUID lowercase and hyphenated, a ULID in one case
/// (PHP's models mint lower-case ULIDs, `Str::ulid()` prints upper case; `Str::isUlid` takes
/// both).
fn parse<K: std::str::FromStr + ToString>(key: &RefKey, key_type: &str) -> Option<K> {
    let text = match key {
        _ if key_type == "bigint" => key.as_int()?.to_string(),
        RefKey::String(text) => text.clone(),
        RefKey::Int(_) => return None,
    };
    if key_type == "ulid" && text != text.to_ascii_uppercase() && text != text.to_ascii_lowercase() {
        return None;
    }
    let parsed: K = text.parse().ok()?;
    let printed = parsed.to_string();
    let canonical = if key_type == "ulid" {
        printed.eq_ignore_ascii_case(&text)
    } else {
        printed == text
    };
    canonical.then_some(parsed)
}

/// A host reference's key as this build stores it, canonical spellings only.
pub(crate) fn host(key: &RefKey) -> Option<HostKey> {
    parse(key, host_key_type())
}

/// The key of a host reference as the ticket tables store it (`tickets.key_type`), canonical
/// spellings only (the PHP `KeyTypes::assertMorphable`).
///
/// # Errors
///
/// [`TicketsError::InvalidConfiguration`](crate::TicketsError::InvalidConfiguration) for a key
/// of another type or spelling.
pub(crate) fn host_key(reference: &ModelRef) -> Result<HostKey, crate::TicketsError> {
    host(&reference.id).ok_or_else(|| {
        crate::TicketsError::InvalidConfiguration(ConfigError::invalid(
            "tickets.key_type",
            host_key_type(),
            format!(
                "the {} key \"{}\" isn't a canonical {} key, the type the ticket tables store host keys as",
                reference.kind,
                reference.id,
                described(host_key_type())
            ),
        ))
    })
}

/// A ticket or guest reference's key as this build stores it, canonical spellings only.
pub(crate) fn ticket(key: &RefKey) -> Option<TicketId> {
    parse(key, primary_key_type())
}

/// A ticket or guest key named in text (a route segment, a link target), canonical spellings
/// only.
pub(crate) fn ticket_text(key: &str) -> Option<TicketId> {
    ticket(&RefKey::String(key.to_owned()))
}

fn to_ref<K: ToString>(id: &K, key_type: &str) -> RefKey {
    let text = id.to_string();
    match key_type {
        "bigint" => text.parse().map_or(RefKey::String(text), RefKey::Int),
        _ => RefKey::String(text),
    }
}

/// A stored host key as the reference key a model carries.
#[allow(clippy::trivially_copy_pass_by_ref)] // one signature for every key type
pub(crate) fn host_ref(id: &HostKey) -> RefKey {
    to_ref(id, host_key_type())
}

/// A stored ticket or guest key as the reference key it carries.
#[allow(clippy::trivially_copy_pass_by_ref)] // one signature for every key type
pub(crate) fn ticket_ref(id: &TicketId) -> RefKey {
    to_ref(id, primary_key_type())
}

/// A host key as the JSON the API and the activity log carry: a number for an integer key,
/// the string otherwise (the PHP `getKey()`).
#[allow(clippy::trivially_copy_pass_by_ref)] // one signature for every key type
pub(crate) fn host_json(id: &HostKey) -> serde_json::Value {
    match host_ref(id) {
        RefKey::Int(id) => serde_json::Value::from(id),
        RefKey::String(text) => serde_json::Value::from(text),
    }
}

/// A guest's key (a ticket key) as a host column stores it: a guest is a requester and a
/// watcher. `None` when the two axes differ (the boot refuses guests then).
#[allow(clippy::trivially_copy_pass_by_ref)] // one signature for every key type
pub(crate) fn guest_host(id: &TicketId) -> Option<HostKey> {
    host(&ticket_ref(id))
}

/// A host column's key as a guest's key, the inverse of [`guest_host`].
#[allow(clippy::trivially_copy_pass_by_ref)] // one signature for every key type
pub(crate) fn host_guest(id: &HostKey) -> Option<TicketId> {
    ticket(&host_ref(id))
}

/// A ticket or guest key as JSON: a number for an integer key, the string otherwise.
#[allow(clippy::trivially_copy_pass_by_ref)] // one signature for every key type
pub(crate) fn ticket_json(id: &TicketId) -> serde_json::Value {
    match ticket_ref(id) {
        RefKey::Int(id) => serde_json::Value::from(id),
        RefKey::String(text) => serde_json::Value::from(text),
    }
}

/// A reference key as the JSON the activity log and the API carry (the PHP `getKey()`): a host
/// or ticket key in its canonical form, a number for an integer key; `null` for a key of no
/// type this build stores.
pub(crate) fn ref_json(key: &RefKey) -> serde_json::Value {
    let canonical = host(key)
        .map(|id| host_ref(&id))
        .or_else(|| ticket(key).map(|id| ticket_ref(&id)));
    match canonical {
        Some(RefKey::Int(id)) => serde_json::Value::from(id),
        Some(RefKey::String(text)) => serde_json::Value::from(text),
        None => serde_json::Value::Null,
    }
}

/// Fails when a keyset page holds a key at or before the walk's cursor `after`: the next page
/// would repeat this one forever. ULIDs are bound and stored lower case, as PHP's `HasUlids`
/// writes them; upper-case rows an earlier build left compare below every lower-case bound, so
/// store them lower case once (`update … set id = lower(id)`).
pub(crate) fn advanced<'a, K: PartialOrd + std::fmt::Display + 'a>(
    table: &str,
    after: Option<&K>,
    page: impl IntoIterator<Item = &'a K>,
) -> Result<(), crate::TicketsError> {
    match after {
        Some(after) if page.into_iter().any(|key| key <= after) => Err(crate::TicketsError::InvalidConfiguration(
            ConfigError::conflict(format!(
                "Paging [{table}] stopped: the keys did not move past [{after}]. ULID keys must be stored lower case."
            )),
        )),
        _ => Ok(()),
    }
}

/// The zero key of `key_type` (`0`, the nil UUID, 26 zeros): a key no row holds, for a lookup
/// that must match nothing or a placeholder (`Ulid` has no `Default`).
fn zero<K: std::str::FromStr>(key_type: &str) -> K {
    let text = match key_type {
        "ulid" => "0".repeat(26),
        "uuid" => "00000000-0000-0000-0000-000000000000".to_owned(),
        _ => "0".to_owned(),
    };
    match text.parse() {
        Ok(key) => key,
        Err(_) => unreachable!("the zero key of [{key_type}] parses"),
    }
}

/// The zero host key ([`zero`]).
pub(crate) fn zero_host() -> HostKey {
    zero(host_key_type())
}

/// The zero ticket key ([`zero`]).
pub(crate) fn zero_ticket() -> TicketId {
    zero(primary_key_type())
}

/// The host key a factory row gets when none is named: a random positive integer, or a fresh
/// string key.
pub(crate) fn placeholder_host(fake: &mut laravel::model::Faker) -> HostKey {
    #[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
    {
        fake.number(1..=i64::from(i32::MAX))
    }
    #[cfg(feature = "ulid-keys")]
    {
        fake.ulid()
    }
    #[cfg(feature = "uuid-keys")]
    {
        fake.uuid()
    }
}

/// The ticket key a factory row points at when none is named: `number`, or a fresh string key.
pub(crate) fn placeholder_ticket(number: i64) -> TicketId {
    #[cfg(not(any(feature = "ulid-ids", feature = "uuid-ids")))]
    {
        number
    }
    #[cfg(any(feature = "ulid-ids", feature = "uuid-ids"))]
    let _ = number;
    #[cfg(feature = "ulid-ids")]
    {
        laravel::str::ulid()
    }
    #[cfg(feature = "uuid-ids")]
    {
        laravel::str::uuid7()
    }
}

/// A host morph pair, `{name}_type` + `{name}_id` indexed together, its id typed as this build's
/// [`HostKey`] (the PHP `morphKey($name, tickets.key_type)`).
pub(crate) fn host_morphs(table: &mut laravel::db::schema::Blueprint, name: &str, nullable: bool) {
    #[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
    if nullable {
        table.nullable_morphs(name);
    } else {
        table.morphs(name);
    }
    #[cfg(feature = "uuid-keys")]
    if nullable {
        table.nullable_uuid_morphs(name);
    } else {
        table.uuid_morphs(name);
    }
    #[cfg(feature = "ulid-keys")]
    if nullable {
        table.nullable_ulid_morphs(name);
    } else {
        table.ulid_morphs(name);
    }
}

/// A host key column on its own, typed as this build's [`HostKey`] (the PHP
/// `ownerKey($name, tickets.key_type)`). The caller adds `nullable()` and the index.
pub(crate) fn host_column<'a>(
    table: &'a mut laravel::db::schema::Blueprint,
    name: &str,
) -> &'a mut laravel::db::schema::ColumnDefinition {
    #[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
    return table.foreign_id(name);
    #[cfg(feature = "uuid-keys")]
    return table.uuid(name);
    #[cfg(feature = "ulid-keys")]
    return table.ulid(name);
}

/// The `tickets.id` / `ticket_guests.id` column. A uuid or ulid key gets an explicit primary
/// key (the PHP migrations' `primary('id')`).
pub(crate) fn ticket_primary_key(table: &mut laravel::db::schema::Blueprint) {
    #[cfg(not(any(feature = "ulid-ids", feature = "uuid-ids")))]
    table.id();
    #[cfg(feature = "uuid-ids")]
    {
        table.uuid("id");
        table.primary("id");
    }
    #[cfg(feature = "ulid-ids")]
    {
        table.ulid("id");
        table.primary("id");
    }
}

/// A column pointing at a ticket, typed like `tickets.id`, not indexed (the PHP
/// `ownerKey($name, tickets.primary_key_type, index: false)`).
pub(crate) fn ticket_column<'a>(
    table: &'a mut laravel::db::schema::Blueprint,
    name: &str,
) -> &'a mut laravel::db::schema::ColumnDefinition {
    #[cfg(not(any(feature = "ulid-ids", feature = "uuid-ids")))]
    return table.foreign_id(name);
    #[cfg(feature = "uuid-ids")]
    return table.uuid(name);
    #[cfg(feature = "ulid-ids")]
    return table.ulid(name);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
    #[test]
    fn integer_host_keys_are_canonical() {
        assert_eq!(host(&RefKey::Int(7)), Some(7));
        for spelling in ["05", "+5", " 5", "abc", "9223372036854775808"] {
            assert_eq!(host(&RefKey::String(spelling.into())), None, "{spelling}");
        }
        assert_eq!(host_ref(&9), RefKey::Int(9));
        assert_eq!(host_json(&9), serde_json::json!(9));
        assert_eq!(described(host_key_type()), "integer");
    }

    #[cfg(feature = "uuid-keys")]
    #[test]
    fn uuid_host_keys_are_canonical() {
        let spelled = "0193b6a2-6f1e-7c3a-9d2b-4c5e6f708192";
        let parsed = host(&RefKey::String(spelled.into()));
        assert_eq!(parsed.map(|id| id.to_string()).as_deref(), Some(spelled));
        assert_eq!(host(&RefKey::String(spelled.to_uppercase())), None);
        assert_eq!(host(&RefKey::String(spelled.replace('-', ""))), None);
        assert_eq!(host(&RefKey::Int(5)), None);
        assert_eq!(parsed.map(|id| host_ref(&id)), Some(RefKey::String(spelled.into())));
        assert_eq!(parsed.map(|id| host_json(&id)), Some(serde_json::json!(spelled)));
        assert_eq!(described(host_key_type()), "UUID");
    }

    #[cfg(feature = "ulid-keys")]
    #[test]
    fn ulid_host_keys_take_one_case() {
        let spelled = "01HZY3M5Q8V2N4K6R9T0W1X2Y3";
        let parsed = host(&RefKey::String(spelled.into()));
        // Read in either case, printed (and so bound and stored) lower case, as PHP's `HasUlids`.
        assert_eq!(parsed.map(|id| id.to_string()), Some(spelled.to_lowercase()));
        assert_eq!(host(&RefKey::String(spelled.to_lowercase())), parsed);
        assert_eq!(host(&RefKey::String("01HZY3M5Q8V2N4K6R9T0w1x2y3".into())), None);
        assert_eq!(host(&RefKey::Int(5)), None);
        assert_eq!(described(host_key_type()), "ULID");
    }

    #[cfg(not(any(feature = "ulid-ids", feature = "uuid-ids")))]
    #[test]
    fn integer_ticket_keys_are_canonical() {
        assert_eq!(ticket_text("12"), Some(12));
        assert_eq!(ticket_text("012"), None);
        assert_eq!(ticket_ref(&12), RefKey::Int(12));
    }

    #[cfg(any(feature = "ulid-ids", feature = "uuid-ids"))]
    #[test]
    fn string_ticket_keys_round_trip() {
        let id: TicketId = if cfg!(feature = "ulid-ids") {
            "01HZY3M5Q8V2N4K6R9T0W1X2Y3".parse().ok()
        } else {
            "0193b6a2-6f1e-7c3a-9d2b-4c5e6f708192".parse().ok()
        }
        .unwrap_or_else(zero_ticket);
        assert_eq!(ticket(&ticket_ref(&id)), Some(id));
        assert_eq!(ticket(&RefKey::Int(5)), None);
        if cfg!(feature = "ulid-ids") {
            // One case only: `Ulid`'s own parser would read mixed case.
            assert_eq!(
                ticket_text("01HZY3M5Q8V2N4K6R9T0W1X2Y3").map(|id| id.to_string()),
                Some(id.to_string())
            );
            assert_eq!(ticket_text("01hzy3m5q8v2n4k6r9t0w1x2y3"), Some(id));
            assert_eq!(ticket_text("01HZY3M5Q8V2N4K6R9T0w1x2y3"), None);
        }
        assert_eq!(
            described(primary_key_type()),
            if cfg!(feature = "ulid-ids") { "ULID" } else { "UUID" }
        );
    }

    #[test]
    fn a_page_that_does_not_move_past_the_cursor_stops_the_walk() {
        assert!(advanced("tickets", None, [&5_i64]).is_ok());
        assert!(advanced("tickets", Some(&5_i64), [&6_i64, &7]).is_ok());
        let stuck = advanced("tickets", Some(&5_i64), [&6_i64, &5])
            .err()
            .map(|error| error.to_string());
        assert!(stuck.is_some_and(|message| message.contains("did not move past [5]")));
    }

    #[test]
    fn the_key_types_name_the_build() {
        assert!(matches!(primary_key_type(), "bigint" | "uuid" | "ulid"));
        assert!(matches!(host_key_type(), "bigint" | "uuid" | "ulid"));
    }
}
