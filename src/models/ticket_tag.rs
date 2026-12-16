use laravel::model::{Changes, Draft, Faker, Hooks, IntoCreate, create, factory, model};
use laravel::time::Timestamp;
use package_toolkit_for_rust_laravel::database::SoftDeletable;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use sluggable_for_rust_laravel::{SlugDefinition, SlugOptions, Sluggable};

/// A tag, free-form or curated, global or per project. Its slug is unique within the project
/// and follows the name.
#[model(hooks)]
pub struct TicketTag {
    /// The key.
    pub id: i64,
    /// The project's morph name.
    pub project_type: Option<String>,
    /// The project's key.
    pub project_id: Option<crate::keys::HostKey>,
    /// The name.
    pub name: String,
    /// The slug.
    #[default]
    pub slug: String,
    /// The colour (`#rrggbb`).
    pub color: Option<String>,
    /// When created.
    pub created_at: Option<Timestamp>,
    /// When last changed.
    pub updated_at: Option<Timestamp>,
    /// When trashed.
    pub deleted_at: Option<Timestamp>,
}

impl TicketTag {
    /// Whether the tag is trashed.
    #[must_use]
    pub const fn trashed(&self) -> bool {
        self.deleted_at.is_some()
    }

    /// Rows not trashed.
    #[must_use]
    pub fn kept() -> laravel::db::Condition {
        Self::deleted_at.is_null()
    }

    /// Trashed rows only.
    #[must_use]
    pub fn only_trashed() -> laravel::db::Condition {
        Self::deleted_at.is_not_null()
    }

    /// The project, if any.
    #[must_use]
    pub fn project(&self) -> Option<ModelRef> {
        match (&self.project_type, self.project_id) {
            (Some(kind), Some(id)) => Some(ModelRef::new(kind.clone(), crate::keys::host_ref(&id))),
            _ => None,
        }
    }
}

impl SoftDeletable for TicketTag {
    const DELETED_AT: Option<&'static str> = Some("deleted_at");
}

impl Sluggable for TicketTag {
    fn slug_options() -> SlugOptions<Self> {
        SlugOptions::new([SlugDefinition::new(Self::slug)
            .from(Self::name)
            .max_length(crate::support::tags::SLUG_LENGTH)
            .unique_within(Self::project_type)
            .unique_within(Self::project_id)
            .regenerate_on_update()
            .keep_history(false)])
    }
}

impl Hooks for TicketTag {
    async fn creating(draft: &mut Draft<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::creating(draft).await
    }

    async fn updating(&mut self, changes: &Changes<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::updating(self, changes).await
    }
}

/// Builds [`TicketTag`] rows.
#[factory(TicketTag)]
pub struct TicketTagFactory;

impl TicketTagFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<TicketTag> {
        create!(TicketTag {
            name: fake.unique().word()
        })
    }
}
