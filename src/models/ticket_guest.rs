use attributes_for_rust_laravel::{AttributeDefinition, AttributeType, HasAttributes, UniqueScope};
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;
use package_toolkit_for_rust_laravel::database::SoftDeletable;

use crate::config::{GuestFieldType, TicketsConfig};

/// A guest requester: someone without an account. It stores no fixed PII columns; every guest
/// field (`TicketsConfig::guest_fields`) is an attribute.
#[model(morph = "ticket_guest")]
pub struct TicketGuest {
    /// The key ([`TicketId`](crate::TicketId): `TICKETS_PRIMARY_KEY_TYPE`).
    pub id: crate::keys::TicketId,
    /// When created.
    pub created_at: Option<Timestamp>,
    /// When last changed.
    pub updated_at: Option<Timestamp>,
    /// When trashed.
    pub deleted_at: Option<Timestamp>,
}

impl TicketGuest {
    /// Guests not trashed.
    #[must_use]
    pub fn kept() -> laravel::db::Condition {
        Self::deleted_at.is_null()
    }

    /// Trashed guests only.
    #[must_use]
    pub fn only_trashed() -> laravel::db::Condition {
        Self::deleted_at.is_not_null()
    }
}

impl SoftDeletable for TicketGuest {
    const DELETED_AT: Option<&'static str> = Some("deleted_at");
}

impl HasAttributes for TicketGuest {
    fn attribute_definitions() -> Vec<AttributeDefinition> {
        let settings = TicketsConfig::current();
        settings
            .guest_field_set()
            .unwrap_or_default()
            .into_iter()
            .map(|field| {
                let kind = match field.kind {
                    GuestFieldType::String => AttributeType::String,
                    GuestFieldType::Integer => AttributeType::Integer,
                    GuestFieldType::Float => AttributeType::Float,
                    GuestFieldType::Boolean => AttributeType::Boolean,
                };
                // The guest fields' rules run in the package (with the PHP messages) before any
                // write; the definition carries the type, uniqueness and encryption.
                let mut definition = AttributeDefinition::new(field.name.clone(), kind);
                if field.identifying {
                    definition = definition.unique(UniqueScope::Owner);
                }
                if field.encrypted {
                    definition = definition.encrypted();
                }
                definition
            })
            .collect()
    }
}

/// Builds [`TicketGuest`] rows (no fields: set them with the guests API).
#[factory(TicketGuest)]
pub struct TicketGuestFactory;

impl TicketGuestFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<TicketGuest> {
        create!(TicketGuest {})
    }
}
