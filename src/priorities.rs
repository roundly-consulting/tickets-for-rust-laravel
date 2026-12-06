//! The priority set (the PHP twin's swappable `tickets.priority.enum`): the shipped
//! [`TicketPriority`] cases, or the host's own, registered on the provider.

use enums_for_rust_laravel::Helpers;

use crate::enums::TicketPriority;

/// One priority: its stored value, sort weight, label and colour.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Priority {
    /// The stored value (`high`).
    pub value: String,
    /// The sort weight: higher is more urgent.
    pub weight: i64,
    /// The label key (`tickets::enums.ticket_priority.high`) or a literal label.
    pub label: String,
    /// The colour.
    pub color: Option<String>,
}

impl Priority {
    /// A priority `value` of `weight`, labelled `label`.
    pub fn new(value: impl Into<String>, weight: i64, label: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            weight,
            label: label.into(),
            color: None,
        }
    }

    /// With a colour.
    #[must_use]
    pub fn color(mut self, color: impl Into<String>) -> Self {
        self.color = Some(color.into());
        self
    }

    /// The label in the current locale.
    #[must_use]
    pub fn label(&self) -> String {
        package_toolkit_for_rust_laravel::translation::trans(&self.label)
    }
}

/// The priorities tickets accept, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Priorities(Vec<Priority>);

impl Default for Priorities {
    fn default() -> Self {
        Self::shipped()
    }
}

impl Priorities {
    /// The shipped [`TicketPriority`] cases.
    #[must_use]
    pub fn shipped() -> Self {
        Self(
            TicketPriority::ALL
                .iter()
                .map(|case| Priority {
                    value: case.as_str().to_owned(),
                    weight: case.weight(),
                    label: format!("tickets::enums.ticket_priority.{}", case.as_str()),
                    color: case.color().map(str::to_owned),
                })
                .collect(),
        )
    }

    /// A custom set.
    pub fn new(priorities: impl IntoIterator<Item = Priority>) -> Self {
        Self(priorities.into_iter().collect())
    }

    /// Every priority.
    #[must_use]
    pub fn all(&self) -> &[Priority] {
        &self.0
    }

    /// The priority stored as `value`.
    #[must_use]
    pub fn get(&self, value: &str) -> Option<&Priority> {
        self.0.iter().find(|priority| priority.value == value)
    }

    /// The set the application registered (the shipped one when none is).
    pub async fn current() -> Self {
        match package_toolkit_for_rust_laravel::app::resolve::<Self>().await {
            Ok(priorities) => (*priorities).clone(),
            Err(_) => Self::shipped(),
        }
    }
}
