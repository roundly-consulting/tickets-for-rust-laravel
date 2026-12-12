//! The installation checks behind `tickets:doctor` (the PHP `Support\Doctor`).

use laravel::model::Model;
use package_toolkit_for_rust_laravel::translation;

use crate::NAMESPACE;
use crate::config::TicketsConfig;
use crate::data::DoctorCheck;
use crate::enums::NotificationType;
use crate::lifecycle::TicketLifecycle;
use crate::models::Ticket;
use crate::priorities::Priorities;

fn check(section: &str, code: &str, message: String, level: &str) -> DoctorCheck {
    DoctorCheck {
        section: section.to_owned(),
        code: code.to_owned(),
        message,
        level: level.to_owned(),
    }
}

fn message(key: &str, replace: &[(&str, &str)]) -> String {
    crate::error::message(&format!("doctor.{key}"), replace)
}

/// Every check, by section.
pub(crate) async fn checks() -> Vec<DoctorCheck> {
    let config = TicketsConfig::current();
    let mut checks = vec![
        // Laravel Rust reads every key from the environment with its default: nothing a
        // published file could leave unset.
        check("config", "keys", message("config_ok", &[]), "ok"),
    ];
    let comments = laravel::config()
        .get::<comments_for_rust_laravel::CommentsConfig>()
        .is_some();
    checks.push(match config.validate_key_alignment(comments) {
        Ok(()) => check(
            "keys",
            "alignment",
            message("keys_ok", &[("type", crate::keys::host_key_type())]),
            "ok",
        ),
        Err(error) => check("keys", "alignment", error.to_string(), "error"),
    });
    if let Err(error) = config.validate() {
        checks.push(check("config", "values", error.to_string(), "error"));
    }
    checks.extend(lifecycle(&config));
    checks.extend(Box::pin(priority(&config)).await);
    checks.extend(Box::pin(authorization(&config)).await);
    checks.push(check("aliases", "maps", message("aliases_ok", &[]), "ok"));
    checks.push(match config.guest_field_set() {
        Ok(fields) => {
            let names: Vec<String> = fields.into_iter().map(|field| field.name).collect();
            check(
                "guests",
                "fields",
                message("guest_fields_ok", &[("list", &names.join(", "))]),
                "ok",
            )
        }
        Err(error) => check("guests", "fields", error.to_string(), "error"),
    });
    checks.push(check("conversation", "meta", message("meta_ok", &[]), "ok"));
    checks.extend(Box::pin(attachments(&config)).await);
    checks.extend(Box::pin(api(&config)).await);
    checks.extend(notifications(&config));
    checks.extend(due(&config));
    checks
}

fn lifecycle(config: &TicketsConfig) -> Vec<DoctorCheck> {
    let definition = crate::lifecycle::definition();
    let mut checks = vec![match crate::validate_lifecycle(&*definition) {
        Ok(()) => check(
            "lifecycle",
            "contract",
            message("lifecycle_ok", &[("class", &definition.name())]),
            "ok",
        ),
        Err(error) => check("lifecycle", "contract", error.to_string(), "error"),
    }];
    if let Err(error) = config.defer_required_in() {
        checks.push(check("lifecycle", "defer_required_in", error.to_string(), "error"));
    }
    checks.push(check(
        "lifecycle",
        "conveniences",
        message("conveniences", &[("list", &TicketLifecycle::TRANSITIONS.join(", "))]),
        "ok",
    ));
    checks
}

async fn priority(config: &TicketsConfig) -> Vec<DoctorCheck> {
    let priorities = Box::pin(Priorities::current()).await;
    let default = match config.default_priority_checked(&priorities) {
        Ok(default) => default,
        Err(error) => return vec![check("priority", "enum", error.to_string(), "error")],
    };
    let mut checks = vec![check(
        "priority",
        "enum",
        message("priority_ok", &[("class", "Priorities"), ("default", &default)]),
        "ok",
    )];
    let known: Vec<String> = priorities.all().iter().map(|priority| priority.value.clone()).collect();
    let unknown = laravel::db::table(<Ticket as Model>::META.table)
        .filter(laravel::db::col("deleted_at").is_null())
        .filter(laravel::db::col("priority").is_not_in(known))
        .count()
        .await
        .unwrap_or(0);
    if unknown > 0 {
        let count = i64::try_from(unknown).unwrap_or(i64::MAX);
        let line = translation::choice(
            &format!("{NAMESPACE}::messages.doctor.priority_unknown"),
            count,
            &[("count", &count.to_string()), ("class", "Priorities")],
        );
        checks.push(check("priority", "stored", line, "warning"));
    }
    checks
}

async fn authorization(config: &TicketsConfig) -> Vec<DoctorCheck> {
    let abilities = [
        config.ability_agent.clone(),
        config.ability_assign.clone(),
        config.ability_merge.clone(),
        config.ability_manage.clone(),
    ];
    let list = abilities.join(", ");
    let bound = package_toolkit_for_rust_laravel::app::resolve::<dyn crate::authorization::TicketsGate>()
        .await
        .is_ok();
    vec![if bound {
        check(
            "authorization",
            "abilities",
            message("abilities_ok", &[("list", &list)]),
            "ok",
        )
    } else {
        check(
            "authorization",
            "abilities",
            message("abilities_undefined", &[("list", &list)]),
            "warning",
        )
    }]
}

/// Ticket attachments are private: on the web-served `public` disk a private file is still
/// reachable under /storage. Their download URLs are the disk's own temporary URLs, or
/// media-library's signed stream route: with that route off and a disk that mints none, every
/// attachment URL the API renders fails.
async fn attachments(config: &TicketsConfig) -> Vec<DoctorCheck> {
    let disk = config.disk();
    let mut checks = vec![if disk == "public" {
        check(
            "attachments",
            "disk",
            message("attachments_public", &[("disk", &disk)]),
            "warning",
        )
    } else {
        check(
            "attachments",
            "disk",
            message("attachments_ok", &[("disk", &disk)]),
            "ok",
        )
    }];
    let streams = laravel::config()
        .get::<media_library_for_rust_laravel::MediaConfig>()
        .is_none_or(|media| media.stream_enabled);
    if streams {
        checks.push(check(
            "attachments",
            "temporary_urls",
            message("temporary_urls_stream", &[]),
            "ok",
        ));
        return checks;
    }
    // Ticket attachments, and the reply and note attachments comments keeps privately.
    let private = laravel::config()
        .get::<comments_for_rust_laravel::CommentsConfig>()
        .map_or_else(
            || "local".to_owned(),
            comments_for_rust_laravel::CommentsConfig::private_disk,
        );
    let mut disks = vec![disk];
    if !disks.contains(&private) {
        disks.push(private);
    }
    let mut failing = Vec::new();
    for name in &disks {
        if !Box::pin(presigns(name)).await {
            failing.push(name.clone());
        }
    }
    checks.push(if failing.is_empty() {
        check(
            "attachments",
            "temporary_urls",
            message("temporary_urls_native", &[("list", &disks.join(", "))]),
            "ok",
        )
    } else {
        check(
            "attachments",
            "temporary_urls",
            message("temporary_urls_missing", &[("list", &failing.join(", "))]),
            if config.routes.0 { "error" } else { "warning" },
        )
    });
    checks
}

/// Whether the disk mints temporary URLs of its own (S3 and friends, or a local disk with a
/// mount that serves signed URLs): signing one for a probe path tells.
async fn presigns(disk: &str) -> bool {
    let Ok(disk) = laravel::storage::disk(disk) else {
        return false;
    };
    let until = crate::support::dates::now() + laravel::time::SignedDuration::from_mins(1);
    disk.temporary_url("tickets-doctor-probe", until).await.is_ok()
}

/// Whether guests would be mailed without a link (no guest routes, the default generator).
pub(crate) fn guest_mail_without_links(config: &TicketsConfig) -> bool {
    config.notifies_guests() && guest_links_unavailable(config)
}

fn guest_links_unavailable(config: &TicketsConfig) -> bool {
    !(config.routes.0 && config.guests.0)
}

/// The API: its policy (the packaged rules, which read the agent abilities from the bound
/// [`TicketsGate`](crate::TicketsGate): without one, the served API refuses every agent), whether
/// it is served, and whether the default guest-link generator can mint a link at all.
async fn api(config: &TicketsConfig) -> Vec<DoctorCheck> {
    let gate = package_toolkit_for_rust_laravel::app::resolve::<dyn crate::authorization::TicketsGate>()
        .await
        .is_ok();
    let mut checks = vec![
        if config.routes.0 && !gate {
            let abilities = [config.ability_agent.as_str(), config.ability_manage.as_str()].join(", ");
            check(
                "api",
                "policy",
                message("abilities_undefined", &[("list", &abilities)]),
                "error",
            )
        } else {
            check(
                "api",
                "policy",
                message("policy_ok", &[("class", "TicketPolicy")]),
                "ok",
            )
        },
        if config.routes.0 {
            check("api", "routes", message("routes_on", &[]), "ok")
        } else {
            check("api", "routes", message("routes_off", &[]), "ok")
        },
    ];
    if guest_links_unavailable(config) {
        checks.push(if guest_mail_without_links(config) {
            check("api", "guest_links", message("guest_links_notified", &[]), "error")
        } else {
            check("api", "guest_links", message("guest_links_unavailable", &[]), "warning")
        });
    }
    checks
}

fn notifications(config: &TicketsConfig) -> Vec<DoctorCheck> {
    let mut checks = vec![if config.notifications.0 {
        check(
            "notifications",
            "enabled",
            message(
                "notifications_on",
                &[("list", &config.notification_channels().join(", "))],
            ),
            "ok",
        )
    } else {
        check("notifications", "enabled", message("notifications_off", &[]), "ok")
    }];
    {
        let off: Vec<&str> = NotificationType::ALL
            .iter()
            .filter(|kind| !config.notification_on(**kind))
            .map(|kind| kind.as_str())
            .collect();
        let list = if off.is_empty() {
            "—".to_owned()
        } else {
            off.join(", ")
        };
        checks.push(check(
            "notifications",
            "types",
            message("notification_types", &[("list", &list)]),
            "ok",
        ));
        if let Err(error) = config.notification_url_template() {
            checks.push(check("notifications", "url", error.to_string(), "error"));
        }
    }
    checks
}

fn due(config: &TicketsConfig) -> Vec<DoctorCheck> {
    let mut checks = Vec::new();
    if let Err(error) = config.due_soon() {
        checks.push(check("due", "soon_window", error.to_string(), "error"));
    }
    if let Err(error) = config.auto_close() {
        checks.push(check("due", "auto_close", error.to_string(), "error"));
    }
    if let Err(error) = config.due_skipped() {
        checks.push(check("due", "skip_categories", error.to_string(), "error"));
    }
    checks.push(check("due", "schedule", message("schedule", &[]), "ok"));
    checks
}
