//! Ticket input checks (the PHP `TicketInput`).

use crate::config::TicketsConfig;
use crate::error::{TicketsError, message};
use crate::models::TicketCategory;
use crate::priorities::Priorities;

/// A valid subject: trimmed, 1–255 characters.
pub(crate) fn subject(subject: &str) -> Result<String, TicketsError> {
    let subject = subject.trim();
    if subject.is_empty() || subject.chars().count() > 255 {
        return Err(TicketsError::invalid("subject", message("ticket.invalid_subject", &[])));
    }
    Ok(subject.to_owned())
}

/// A configured channel (the default one for `None`).
pub(crate) fn channel(channel: Option<&str>) -> Result<String, TicketsError> {
    let config = TicketsConfig::current();
    let channel = match channel {
        Some(channel) => channel.to_owned(),
        None => config.channel_default()?,
    };
    if !config.channel_list()?.contains(&channel) {
        return Err(TicketsError::invalid(
            "channel",
            message("ticket.unknown_channel", &[("channel", &channel)]),
        ));
    }
    Ok(channel)
}

/// A live, active category of the ticket's project (or a global one).
pub(crate) async fn category(
    id: i64,
    project_type: Option<&str>,
    project_id: Option<crate::keys::HostKey>,
) -> Result<TicketCategory, TicketsError> {
    let category = Box::pin(super::tree::resolve(id)).await?;
    if category.trashed() || !category.is_active {
        return Err(TicketsError::InvalidCategory {
            key_message: "category.inactive",
            max: 0,
            value: String::new(),
        });
    }
    if category.project_type.is_some()
        && (category.project_type.as_deref() != project_type || category.project_id != project_id)
    {
        return Err(TicketsError::InvalidCategory {
            key_message: "category.project_mismatch",
            max: 0,
            value: String::new(),
        });
    }
    Ok(category)
}

/// A configured priority's stored value.
pub(crate) async fn priority(priority: &str) -> Result<String, TicketsError> {
    match Box::pin(Priorities::current()).await.get(priority) {
        Some(found) => Ok(found.value.clone()),
        None => Err(TicketsError::invalid(
            "priority",
            message("ticket.unknown_priority", &[]),
        )),
    }
}

/// The priority of a new ticket: the nearest category default, else the configured default.
pub(crate) async fn default_priority(category: Option<&TicketCategory>) -> Result<String, TicketsError> {
    let priorities = Box::pin(Priorities::current()).await;
    if let Some(category) = category {
        let inherited = super::tree::nearest(category, |node| {
            node.default_priority
                .as_deref()
                .and_then(|value| priorities.get(value))
                .map(|found| found.value.clone())
        })
        .await?;
        if let Some(inherited) = inherited {
            return Ok(inherited);
        }
    }
    Ok(TicketsConfig::current().default_priority_checked(&priorities)?)
}
