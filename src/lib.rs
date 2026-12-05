//! Helpdesk tickets for Laravel Rust, the twin of `tickets-for-laravel`: references per sequence,
//! a status lifecycle, custom fields, assignment, due dates, conversations, attachments, guests,
//! tags, links, merges and a JSON API.

// Every inner await is boxed to keep debug-build futures small, which deepens the `Send` proofs.
#![recursion_limit = "256"]

pub mod actions;
pub mod authorization;
mod commands;
mod config;
mod contract;
pub mod contracts;
pub mod data;
pub mod enums;
pub mod error;
pub mod events;
mod fake;
mod http;
pub mod index;
mod lifecycle;
mod listeners;
mod manager;
pub mod models;
pub mod notifications;
mod operation;
pub mod parties;
mod priorities;
mod provider;
pub mod resources;
pub mod scopes;
mod support;

pub use authorization::{AgentScope, TicketsGate, UnrestrictedAgentScope};
pub use config::{Flag, GuestField, GuestFieldType, Normalize, TicketsConfig};
pub use contract::TicketsApi;
pub use contracts::{AssignmentStrategy, ConversationLock, DueDateResolver, GuestLinkGenerator};
pub use error::TicketsError;
pub use fake::{RecordedOperation, TicketsFake};
pub use lifecycle::{TicketLifecycle, TicketLifecycleDefinition, validate_lifecycle};
pub use manager::{
    Categories, CategoryBuilder, CategoryNode, FieldBuilder, Fields, Guests, ProjectTickets, Tags, TicketAttachments,
    TicketBuilder, TicketFields, TicketHandle, TicketLinks, TicketTags, TicketWatchers, TicketsManager, tickets,
};
pub use models::{
    Ticket, TicketActivity, TicketCategory, TicketField, TicketGuest, TicketLink, TicketTag, TicketWatcher,
};
pub use operation::{Acting, Operation, Outcome};
pub use parties::{TicketAssignee, TicketParty, TicketProject};
pub use priorities::{Priorities, Priority};
pub use provider::TicketsServiceProvider;
pub use support::actor::acting_as;
pub use support::durations::Duration;
pub use support::fields::FieldDefinition;

/// The translation namespace.
pub const NAMESPACE: &str = "tickets";
