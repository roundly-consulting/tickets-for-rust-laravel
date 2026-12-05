//! Clears custom field values.

use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::Value;

use crate::error::TicketsError;
use crate::models::Ticket;

use super::SetFieldValues;

/// Clears custom field values (the PHP `ForgetFieldValuesAction`): a write of nulls.
#[derive(Debug, Clone, Copy, Default)]
pub struct ForgetFieldValues;

impl ForgetFieldValues {
    /// Clears the values.
    ///
    /// # Errors
    ///
    /// As [`SetFieldValues`].
    pub async fn execute(
        &self,
        ticket: Ticket,
        keys: Vec<String>,
        by: Option<ModelRef>,
        system: bool,
    ) -> Result<Ticket, TicketsError> {
        let values = keys.into_iter().map(|key| (key, Value::Null)).collect();
        Box::pin(SetFieldValues.execute(ticket, values, by, system)).await
    }
}
