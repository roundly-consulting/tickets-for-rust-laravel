//! Boot checks: a configuration the PHP twin refuses stops the boot.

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
    for (key, value) in [
        ("TICKETS_PRIMARY_KEY_TYPE", "uuid"),
        ("TICKETS_KEY_TYPE", "ulid"),
        ("TICKETS_GUEST_LINK_TTL", "soon"),
        ("TICKETS_ROUTES_MAX_PER_PAGE", "0"),
    ] {
        let error = boot_error(key, value).await;
        assert!(!error.is_empty(), "booted with {key}={value}");
    }
}

#[laravel::test]
async fn the_defaults_boot() {
    assert_eq!(boot_error("TICKETS_ROUTES", "on").await, "");
}
