use laravel::model::{Changes, Draft, Faker, Hooks, IntoCreate, create, factory, model};
use laravel::time::Timestamp;
use package_toolkit_for_rust_laravel::database::SoftDeletable;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use sluggable_for_rust_laravel::{SlugDefinition, SlugOptions, Sluggable};
use translatable_for_rust_laravel::{HasTranslations, TranslatableColumn, Translations};

/// A category of the (per-project) category tree. Name and description are translatable; the
/// slug is unique among its siblings.
#[model(hooks)]
pub struct TicketCategory {
    /// The key.
    pub id: i64,
    /// The parent category.
    pub parent_id: Option<i64>,
    /// The project's morph name.
    pub project_type: Option<String>,
    /// The project's key.
    pub project_id: Option<crate::keys::HostKey>,
    /// The name, per locale.
    pub name: Translations,
    /// The description, per locale.
    pub description: Option<Translations>,
    /// The slug.
    #[default]
    pub slug: String,
    /// The priority of a new ticket in this category (or below).
    pub default_priority: Option<String>,
    /// The default assignee's morph name.
    pub default_assignee_type: Option<String>,
    /// The default assignee's key.
    pub default_assignee_id: Option<crate::keys::HostKey>,
    /// The due offset of a new ticket (an ISO-8601 duration).
    pub default_due_in: Option<String>,
    /// The position among its siblings.
    #[default]
    pub position: i64,
    /// Whether new tickets may use it.
    #[default]
    pub is_active: bool,
    /// When created.
    pub created_at: Option<Timestamp>,
    /// When last changed.
    pub updated_at: Option<Timestamp>,
    /// When trashed.
    pub deleted_at: Option<Timestamp>,
}

impl TicketCategory {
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

    /// The default assignee, if any.
    #[must_use]
    pub fn default_assignee(&self) -> Option<ModelRef> {
        match (&self.default_assignee_type, self.default_assignee_id) {
            (Some(kind), Some(id)) => Some(ModelRef::new(kind.clone(), crate::keys::host_ref(&id))),
            _ => None,
        }
    }

    /// The name in the current locale (with the translatable fallback).
    #[must_use]
    pub fn name_text(&self) -> String {
        crate::support::text::translated(&self.name)
    }

    /// Whether it is trashed.
    #[must_use]
    pub const fn trashed(&self) -> bool {
        self.deleted_at.is_some()
    }
}

impl HasTranslations for TicketCategory {
    fn translatable() -> Vec<TranslatableColumn<Self>> {
        vec![Self::name.into(), Self::description.into()]
    }
}

impl SoftDeletable for TicketCategory {
    const DELETED_AT: Option<&'static str> = Some("deleted_at");
}

impl Sluggable for TicketCategory {
    fn slug_options() -> SlugOptions<Self> {
        SlugOptions::new([SlugDefinition::new(Self::slug)
            .from(Self::name)
            .max_length(191)
            .unique_within(Self::project_type)
            .unique_within(Self::project_id)
            .unique_within(Self::parent_id)
            .keep_history(false)])
    }
}

impl Hooks for TicketCategory {
    async fn creating(draft: &mut Draft<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::creating(draft).await
    }

    async fn updating(&mut self, changes: &Changes<Self>) -> laravel::Result<()> {
        sluggable_for_rust_laravel::updating(self, changes).await
    }
}

/// Builds [`TicketCategory`] rows.
#[factory(TicketCategory)]
pub struct TicketCategoryFactory;

impl TicketCategoryFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<TicketCategory> {
        create!(TicketCategory {
            name: Translations::from_pairs([("en", fake.unique().word())]).unwrap_or_default(),
            is_active: true,
        })
    }
}
