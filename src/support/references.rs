//! Reference numbering (the PHP `AllocateReferenceAction`): one locked `ticket_sequences` row
//! per scope, so concurrent intakes never share a number.

use laravel::model::update;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::config::{TicketsConfig, is_reference_prefix};
use crate::data::AllocatedReference;
use crate::error::TicketsError;
use crate::keys;
use crate::parties;

/// The next reference of the project's sequence (or the global one).
pub(crate) async fn allocate(project: Option<&ModelRef>) -> Result<AllocatedReference, TicketsError> {
    let (scope, prefix) = match project {
        None => ("global".to_owned(), TicketsConfig::current().prefix()?),
        Some(project) => {
            let key = keys::host(&project.id).ok_or(TicketsError::InvalidProject {
                key_message: "project.not_a_project",
                value: project.kind.clone(),
            })?;
            (format!("{}:{key}", project.kind), Box::pin(prefix_of(project)).await?)
        }
    };
    let mut sequence = Box::pin(super::locks::mutex(&scope)).await?;
    let number = sequence.next_number;
    update!(sequence {
        next_number: number + 1
    })
    .await?;
    Ok(AllocatedReference {
        reference: format!("{prefix}-{number}"),
        scope,
        number,
    })
}

async fn prefix_of(project: &ModelRef) -> Result<String, TicketsError> {
    let prefix = Box::pin(parties::project_prefix(project))
        .await?
        .ok_or_else(|| TicketsError::InvalidProject {
            key_message: "project.not_a_project",
            value: project.kind.clone(),
        })?;
    if !is_reference_prefix(&prefix) {
        return Err(TicketsError::InvalidProject {
            key_message: "project.invalid_prefix",
            value: prefix,
        });
    }
    Ok(prefix)
}

/// The `(type, key)` columns of an optional host reference.
pub(crate) fn morph(reference: Option<&ModelRef>) -> Result<(Option<String>, Option<keys::HostKey>), TicketsError> {
    match reference {
        None => Ok((None, None)),
        Some(reference) => {
            let key = keys::host(&reference.id).ok_or_else(|| TicketsError::InvalidProject {
                key_message: "project.not_a_project",
                value: reference.kind.clone(),
            })?;
            Ok((Some(reference.kind.clone()), Some(key)))
        }
    }
}
