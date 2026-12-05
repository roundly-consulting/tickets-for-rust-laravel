use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

/// A reference counter (`scope` = `global` or `<project morph>:<key>`), or an advisory lock row
/// (`lock:categories`, `lock:tags`, `lock:fields`, `lock:links`).
#[model]
pub struct TicketSequence {
    /// The key.
    pub id: i64,
    /// The sequence scope.
    pub scope: String,
    /// The next number the scope hands out.
    pub next_number: i64,
    /// When the row was created.
    pub created_at: Option<Timestamp>,
    /// When the row last changed.
    pub updated_at: Option<Timestamp>,
}

/// Builds [`TicketSequence`] rows.
#[factory(TicketSequence)]
pub struct TicketSequenceFactory;

impl TicketSequenceFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<TicketSequence> {
        create!(TicketSequence {
            scope: format!("scope-{}", fake.unique().alphanumeric(16)),
            next_number: 1_i64,
        })
    }
}
