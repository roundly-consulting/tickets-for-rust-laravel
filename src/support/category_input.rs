//! Category input checks (the PHP `CategoryInput`).

use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::data::Text;
use crate::error::TicketsError;
use crate::parties;
use crate::priorities::Priorities;

use super::durations::Duration;

fn invalid(key_message: &'static str, value: &str) -> TicketsError {
    TicketsError::InvalidCategory {
        key_message,
        max: 0,
        value: value.to_owned(),
    }
}

/// A name with at least one non-blank text.
pub(crate) fn name(name: &Text) -> Result<(), TicketsError> {
    if name.is_filled() {
        Ok(())
    } else {
        Err(invalid("category.empty_name", ""))
    }
}

/// A positive ISO-8601 duration whose due date the calendar holds.
pub(crate) fn due_in(value: Option<&str>) -> Result<Option<String>, TicketsError> {
    match value {
        None => Ok(None),
        Some(value) if Duration::parse(value).is_some_and(|due| due.after(super::dates::now()).is_some()) => {
            Ok(Some(value.to_owned()))
        }
        Some(value) => Err(invalid("category.invalid_due_in", value)),
    }
}

/// A configured priority.
pub(crate) async fn priority(value: Option<&str>) -> Result<Option<String>, TicketsError> {
    let Some(value) = value else {
        return Ok(None);
    };
    match Box::pin(Priorities::current()).await.get(value) {
        Some(found) => Ok(Some(found.value.clone())),
        None => Err(invalid("category.invalid_priority", value)),
    }
}

/// The default assignee's `(type, key)`: a registered assignee type.
pub(crate) fn assignee(
    assignee: Option<&ModelRef>,
) -> Result<(Option<String>, Option<crate::keys::HostKey>), TicketsError> {
    let Some(assignee) = assignee else {
        return Ok((None, None));
    };
    let not_an_assignee = || TicketsError::InvalidAssignee {
        key_message: "assignee.not_an_assignee",
        class: parties::basename(assignee),
    };
    if parties::type_of(parties::Kind::Assignables, &assignee.kind).is_none() {
        return Err(not_an_assignee());
    }
    let key = crate::keys::host(&assignee.id).ok_or_else(not_an_assignee)?;
    Ok((Some(assignee.kind.clone()), Some(key)))
}

/// `category.too_deep` with the cap.
pub(crate) fn too_deep(max: usize) -> TicketsError {
    TicketsError::InvalidCategory {
        key_message: "category.too_deep",
        max,
        value: String::new(),
    }
}

/// A category error without placeholders.
pub(crate) fn error(key_message: &'static str) -> TicketsError {
    invalid(key_message, "")
}
