//! The crate follows the package rules.

// Integer host keys and ticket ids; `tests/string_keys.rs` covers the `uuid-keys` / `ulid-keys` /
// `uuid-ids` / `ulid-ids` builds.
#![cfg(not(any(
    feature = "uuid-keys",
    feature = "ulid-keys",
    feature = "uuid-ids",
    feature = "ulid-ids"
)))]
const DIR: &str = env!("CARGO_MANIFEST_DIR");

/// Every public action (`pub struct` under `src/actions`).
const ACTIONS: usize = 47;

#[test]
fn runtime_dependencies_follow_the_policy() {
    testing_for_rust_laravel::deps::assert_runtime_deps_allowed(
        DIR,
        &["sha3", "async-trait", "image", "simd-adler32", "rsa", "p384", "p521"],
    );
}

#[test]
fn the_manifest_keeps_the_package_rules() {
    testing_for_rust_laravel::manifest::assert_manifest_conforms(DIR);
}

#[test]
fn every_language_has_the_same_lines() {
    testing_for_rust_laravel::lang::assert_locales_match(DIR, &["en", "sk"]);
}

#[test]
fn the_manager_reaches_every_action() {
    testing_for_rust_laravel::api::assert_manager_reaches_every_action(DIR, ACTIONS);
}

// Outside a running application the API answers an error instead of panicking.
#[tokio::test]
async fn the_api_outside_an_app_is_an_error() {
    let manager = tickets_for_rust_laravel::tickets();
    assert!(manager.find("SUP-1", false).await.is_err());
    assert!(manager.categories().make("Hardware").create().await.is_err());
    assert!(manager.tags().all(None).await.is_err());
}
