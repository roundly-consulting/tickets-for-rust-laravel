//! Boot checks: a configuration the PHP twin refuses stops the boot.

// Integer host keys and ticket ids; `tests/string_keys.rs` covers the `uuid-keys` / `ulid-keys` /
// `uuid-ids` / `ulid-ids` builds.
#![cfg(not(any(
    feature = "uuid-keys",
    feature = "ulid-keys",
    feature = "uuid-ids",
    feature = "ulid-ids"
)))]
mod common;

async fn boot_error(key: &str, value: &str) -> String {
    common::configure_with(&[(key, value)])
        .create()
        .boot()
        .await
        .err()
        .map_or_default(|error| error.to_string())
}

#[laravel::test]
async fn invalid_settings_stop_the_boot() {
    let mut missed = Vec::new();
    for (key, value) in [
        ("TICKETS_PRIMARY_KEY_TYPE", "uuid"),
        ("TICKETS_KEY_TYPE", "ulid"),
        ("TICKETS_GUEST_LINK_TTL", "soon"),
        ("TICKETS_ROUTES_MAX_PER_PAGE", "0"),
        ("TICKETS_AUTO_CLOSE_AFTER", "weekly"),
        ("TICKETS_DEFAULT_PRIORITY", "critical"),
        ("TICKETS_REFERENCE_PREFIX", "t k"),
        ("TICKETS_CHANNELS", "Web Form"),
        ("TICKETS_DEFAULT_CHANNEL", "fax"),
        ("TICKETS_DUE_SOON_WINDOW", "later"),
        ("TICKETS_CATEGORIES_MAX_DEPTH", "0"),
        ("TICKETS_LINKS_MAX_DEPTH", "0"),
        ("TICKETS_ATTACHMENTS_BUCKET", "Bad Bucket!"),
        ("TICKETS_ATTACHMENTS_MIMES", "not a mime"),
        ("TICKETS_ATTACHMENTS_MAX_KB", "0"),
        ("TICKETS_ROUTES_PREFIX", "api v1"),
        ("TICKETS_ROUTES_RATE_LIMIT", "0"),
        ("TICKETS_ROUTES_GUEST_RATE_LIMIT", "0"),
        ("TICKETS_ROUTES_BULK_MAX", "0"),
        ("TICKETS_REQUESTER_TRANSITIONS", "Tele-Port"),
        ("TICKETS_NOTIFICATIONS_URL", "not a url"),
        ("TICKETS_NOTIFICATIONS_OFF", "smoke_signal"),
    ] {
        let error = boot_error(key, value).await;
        if error.is_empty() {
            missed.push(format!("{key}={value}"));
        }
    }
    assert!(missed.is_empty(), "booted with {missed:?}");
}

#[laravel::test]
async fn the_defaults_boot() {
    assert_eq!(boot_error("TICKETS_ROUTES", "on").await, "");
}

// Unknown list entries are dropped, as the PHP list readers drop them.
#[laravel::test]
async fn unknown_list_entries_are_dropped() {
    for (key, value) in [
        ("TICKETS_DUE_SKIP_CATEGORIES", "nowhere,pending"),
        ("TICKETS_FIELDS_DEFER_REQUIRED_IN", "limbo,new"),
        ("TICKETS_FIELDS_ALLOWED_RULES", " ,min"),
    ] {
        assert_eq!(boot_error(key, value).await, "", "{key}={value}");
    }
}

// Only booted, never used: the alias registry it installs is process-wide.
#[laravel::test]
async fn a_bad_alias_stops_the_boot() {
    let tickets = tickets_for_rust_laravel::TicketsServiceProvider::new().requester::<common::User>("Bad Alias");
    let booted = common::bare_with(common::environment(&[]), tickets)
        .create()
        .boot()
        .await;
    assert!(booted.is_err());
}
