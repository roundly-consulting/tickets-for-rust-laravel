//! The `tickets:*` console commands, with the PHP twin's names, options and output.

use laravel::console::{Console, command};
use package_toolkit_for_rust_laravel::translation;
use serde_json::json;

use crate::NAMESPACE;
use crate::config::TicketsConfig;
use crate::error::message;
use crate::manager::tickets;
use crate::support::doctor as checks;

fn choice(key: &str, count: u64) -> String {
    let count = i64::try_from(count).unwrap_or(i64::MAX);
    translation::choice(
        &format!("{NAMESPACE}::messages.{key}"),
        count,
        &[("count", &count.to_string())],
    )
}

/// Checks the installation and reports what would break, by section; exits non-zero on any
/// error.
#[command("tickets:doctor")]
pub async fn doctor(
    /// Print the checks as JSON
    #[arg(long)]
    json: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    let checks = checks::checks().await;
    let failed = checks.iter().any(|check| check.level == "error");
    if json {
        let report = json!({
            "ok": !failed,
            "checks": checks.iter().map(|check| json!({
                "section": check.section,
                "code": check.code,
                "level": check.level,
                "message": check.message,
            })).collect::<Vec<_>>(),
        });
        console.line(serde_json::to_string_pretty(&report).unwrap_or_default());
        return Ok(u8::from(failed));
    }
    for check in &checks {
        let line = format!("[{}] {}: {}", check.level.to_uppercase(), check.section, check.message);
        match check.level.as_str() {
            "error" => console.error(line),
            "warning" => console.warn(line),
            _ => console.info(line),
        }
    }
    Ok(u8::from(failed))
}

/// Flags the unresolved tickets past their due date or within the due-soon window of it, each
/// once per due date. Schedule it every five minutes.
#[command("tickets:sweep")]
pub async fn sweep(console: &mut Console) -> laravel::Result<u8> {
    let result = tickets().sweep().await?;
    console.info(choice("sweep.overdue", result.overdue));
    console.info(choice("sweep.due_soon", result.due_soon));
    Ok(0)
}

/// Forgets the custom field values no field of their ticket accounts for any more;
/// `--dry-run` only counts them.
#[command("tickets:prune-fields")]
pub async fn prune_fields(
    /// Count the orphaned values without forgetting them
    #[arg(long)]
    dry_run: bool,
    /// How many tickets to walk at a time
    #[arg(long, default_value = "200")]
    chunk: String,
    console: &mut Console,
) -> laravel::Result<u8> {
    let valid = chunk.len() <= 6
        && chunk.chars().next().is_some_and(|first| ('1'..='9').contains(&first))
        && chunk.chars().all(|c| c.is_ascii_digit());
    let Some(size) = chunk.parse::<u64>().ok().filter(|_| valid) else {
        console.error(message("prune.invalid_chunk", &[]));
        return Ok(2);
    };
    let count = tickets().fields().prune(dry_run, size).await?;
    console.info(choice(if dry_run { "prune.dry_run" } else { "prune.pruned" }, count));
    Ok(0)
}

/// Prints the key types and the remaining installation steps. Laravel Rust runs the package's
/// migrations itself, so there is nothing to publish.
#[command("tickets:install")]
pub async fn install(
    /// Overwrite published files (nothing is published in Laravel Rust)
    #[arg(long)]
    force: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    let _ = force;
    let config = TicketsConfig::current();
    for (key, label) in [
        ("tickets.primary_key_type", "install.key_primary"),
        ("tickets.key_type", "install.key_outbound"),
    ] {
        let value = if key == "tickets.primary_key_type" {
            &config.primary_key_type
        } else {
            &config.key_type
        };
        console.line(format!("{key} — {}: {value}", message(label, &[])));
    }
    console.warn(message("install.key_types", &[]));
    console.info(message("install.next", &[]));
    console.line("  1. laravel migrate");
    console.line(format!("  2. {}", message("install.assignee", &[])));
    console.line("     TicketsServiceProvider::new().requester::<User>(\"user\").assignable::<User>(\"user\")");
    console.line(format!("  3. {}", message("install.abilities", &[])));
    console.line("     app.instance_as(Arc::new(MyGate) as Arc<dyn TicketsGate>)");
    console.line(format!("     {}", message("install.agent_flag", &[])));
    console.line(format!("  4. {}", message("install.schedule", &[])));
    console.line("     schedule.command(\"tickets:sweep\").every_five_minutes();");
    console.line("     schedule.command(\"lifecycle:sweep\").every_minute();");
    console.line("  5. laravel tickets:doctor");
    if checks::guest_mail_without_links(&config) {
        console.line(format!("     {}", message("install.guests", &[])));
    }
    console.line(format!("  {}", message("install.routes", &[])));
    Ok(0)
}
