//! The crate follows the package rules.

const DIR: &str = env!("CARGO_MANIFEST_DIR");

/// Every public action (`pub struct` under `src/actions`).
const ACTIONS: usize = 47;

#[test]
fn runtime_dependencies_follow_the_policy() {
    testing_for_rust_laravel::deps::assert_runtime_deps_allowed(DIR, &["async-trait", "image", "simd-adler32", "rsa"]);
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
