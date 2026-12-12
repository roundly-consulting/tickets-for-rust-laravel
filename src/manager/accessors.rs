//! The definition accessors: categories, fields, tags and guests.

use indexmap::IndexMap;
use laravel::db::{self, Condition};
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde::Serialize;

use super::builders::{CategoryBuilder, FieldBuilder};
use super::perform;
use crate::data::{CategoryData, FieldData, GuestData, TagData, Text, UpdateCategory, UpdateField, UpdateTag};
use crate::enums::FieldType;
use crate::error::TicketsError;
use crate::models::{Ticket, TicketCategory, TicketField, TicketGuest, TicketTag};
use crate::operation::Operation;
use crate::support::fields::FieldDefinition;
use crate::support::{fields, guests, references, tags, tree};

/// A category with its children, as [`Categories::tree`] returns it.
#[derive(Debug, Clone, Serialize)]
pub struct CategoryNode {
    /// The category.
    pub category: TicketCategory,
    /// Its live children, in order.
    pub children: Vec<CategoryNode>,
}

/// The global rows, plus the project's when one is given.
fn visible_in(project_type: Option<&str>, project_id: Option<crate::keys::HostKey>) -> Condition {
    let global = db::col("project_type").is_null();
    match (project_type, project_id) {
        (Some(kind), Some(id)) => global | (db::col("project_type").eq(kind.to_owned()) & db::col("project_id").eq(id)),
        _ => global,
    }
}

/// Category definitions (`tickets().categories()`).
#[derive(Debug, Clone, Copy, Default)]
pub struct Categories;

impl Categories {
    /// A category builder.
    #[must_use]
    pub fn make(&self, name: impl Into<Text>) -> CategoryBuilder {
        CategoryBuilder::new(name.into())
    }

    /// Creates a category.
    ///
    /// # Errors
    ///
    /// As [`CreateCategory`](crate::actions::categories::CreateCategory).
    pub async fn create(&self, data: CategoryData) -> Result<TicketCategory, TicketsError> {
        Box::pin(perform(Operation::CreateCategory(data)))
            .await?
            .into_category()
    }

    /// Changes a category.
    ///
    /// # Errors
    ///
    /// As [`UpdateCategory`](crate::actions::categories::UpdateCategory).
    pub async fn update(
        &self,
        category: &TicketCategory,
        data: UpdateCategory,
    ) -> Result<TicketCategory, TicketsError> {
        Box::pin(perform(Operation::UpdateCategory {
            category: category.clone(),
            data,
        }))
        .await?
        .into_category()
    }

    /// Moves a category under `parent` (`None`: to the root), at `position`.
    ///
    /// # Errors
    ///
    /// As [`MoveCategory`](crate::actions::categories::MoveCategory).
    pub async fn move_to(
        &self,
        category: &TicketCategory,
        parent: Option<i64>,
        position: Option<i64>,
    ) -> Result<TicketCategory, TicketsError> {
        perform(Operation::MoveCategory {
            category: category.clone(),
            parent,
            position,
        })
        .await?
        .into_category()
    }

    /// Deletes a category, moving its tickets to `reassign_to`.
    ///
    /// # Errors
    ///
    /// As [`DeleteCategory`](crate::actions::categories::DeleteCategory).
    pub async fn delete(
        &self,
        category: &TicketCategory,
        reassign_to: Option<i64>,
    ) -> Result<TicketCategory, TicketsError> {
        perform(Operation::DeleteCategory {
            category: category.clone(),
            reassign_to,
            by: None,
        })
        .await?
        .into_category()
    }

    /// Restores a deleted category.
    ///
    /// # Errors
    ///
    /// As [`RestoreCategory`](crate::actions::categories::RestoreCategory).
    pub async fn restore(&self, category: &TicketCategory) -> Result<TicketCategory, TicketsError> {
        Box::pin(perform(Operation::RestoreCategory(category.clone())))
            .await?
            .into_category()
    }

    /// The live category `id`.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn find(&self, id: i64) -> Result<Option<TicketCategory>, TicketsError> {
        crate::manager::running()?;
        Ok(TicketCategory::query()
            .filter(TicketCategory::id.eq(id))
            .filter(TicketCategory::kept())
            .first()
            .await?)
    }

    /// The live category tree: the global categories, plus the project's.
    ///
    /// # Errors
    ///
    /// A database error or a bad project key.
    pub async fn tree(&self, project: Option<&ModelRef>) -> Result<Vec<CategoryNode>, TicketsError> {
        crate::manager::running()?;
        let (kind, id) = references::morph(project)?;
        let scope = visible_in(kind.as_deref(), id);
        let all = TicketCategory::query()
            .filter(TicketCategory::kept())
            .filter(scope)
            .order_by(TicketCategory::position.asc())
            .order_by(TicketCategory::id.asc())
            .get()
            .await?;
        Ok(nodes(&all, None, tree::max_depth()))
    }
}

fn nodes(all: &[TicketCategory], parent: Option<i64>, levels: usize) -> Vec<CategoryNode> {
    all.iter()
        .filter(|category| category.parent_id == parent)
        .map(|category| CategoryNode {
            category: category.clone(),
            children: if levels > 1 {
                nodes(all, Some(category.id), levels - 1)
            } else {
                Vec::new()
            },
        })
        .collect()
}

/// Custom field definitions (`tickets().fields()`).
#[derive(Debug, Clone, Copy, Default)]
pub struct Fields;

impl Fields {
    /// A field builder.
    #[must_use]
    pub fn make(&self, key: impl Into<String>, kind: FieldType) -> FieldBuilder {
        FieldBuilder::new(key, kind)
    }

    /// Defines a field.
    ///
    /// # Errors
    ///
    /// As [`DefineField`](crate::actions::fields::DefineField).
    pub async fn define(&self, data: FieldData) -> Result<TicketField, TicketsError> {
        Box::pin(perform(Operation::DefineField(data))).await?.into_field()
    }

    /// Changes a field definition.
    ///
    /// # Errors
    ///
    /// As [`UpdateField`](crate::actions::fields::UpdateField).
    pub async fn update(&self, field: &TicketField, data: UpdateField) -> Result<TicketField, TicketsError> {
        Box::pin(perform(Operation::UpdateField {
            field: field.clone(),
            data,
        }))
        .await?
        .into_field()
    }

    /// Deletes a field definition (values stay until pruned).
    ///
    /// # Errors
    ///
    /// As [`DeleteField`](crate::actions::fields::DeleteField).
    pub async fn delete(&self, field: &TicketField) -> Result<TicketField, TicketsError> {
        Box::pin(perform(Operation::DeleteField(field.clone())))
            .await?
            .into_field()
    }

    /// Restores a deleted field definition.
    ///
    /// # Errors
    ///
    /// As [`RestoreField`](crate::actions::fields::RestoreField).
    pub async fn restore(&self, field: &TicketField) -> Result<TicketField, TicketsError> {
        Box::pin(perform(Operation::RestoreField(field.clone())))
            .await?
            .into_field()
    }

    /// Forgets values no live field covers; returns how many went (or would, `dry_run`).
    ///
    /// # Errors
    ///
    /// As [`PruneOrphanFieldValues`](crate::actions::fields::PruneOrphanFieldValues).
    pub async fn prune(&self, dry_run: bool, chunk: u64) -> Result<u64, TicketsError> {
        Box::pin(perform(Operation::PruneFields { dry_run, chunk }))
            .await?
            .into_count()
    }

    /// The live field `id`.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn find(&self, id: i64) -> Result<Option<TicketField>, TicketsError> {
        crate::manager::running()?;
        Ok(TicketField::query()
            .filter(TicketField::id.eq(id))
            .filter(TicketField::kept())
            .first()
            .await?)
    }

    /// The live field keyed `key`: the project's over a global one (global only without a
    /// project).
    ///
    /// # Errors
    ///
    /// A database error or a bad project key.
    pub async fn find_by_key(
        &self,
        key: &str,
        project: Option<&ModelRef>,
    ) -> Result<Option<TicketField>, TicketsError> {
        crate::manager::running()?;
        let (kind, id) = references::morph(project)?;
        let scope = visible_in(kind.as_deref(), id);
        let found = TicketField::query()
            .filter(TicketField::key.eq(key.to_owned()))
            .filter(TicketField::kept())
            .filter(scope)
            .get()
            .await?;
        Ok(project_first(found, |field| field.project_type.is_some()))
    }

    /// The active fields a ticket's scope offers, by key.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn for_ticket(&self, ticket: &Ticket) -> Result<IndexMap<String, FieldDefinition>, TicketsError> {
        crate::manager::running()?;
        Box::pin(fields::for_ticket(ticket)).await
    }

    /// The active fields a category's tickets get, in its project (default: the category's).
    ///
    /// # Errors
    ///
    /// A database error or a bad project key.
    pub async fn for_category(
        &self,
        category: &TicketCategory,
        project: Option<&ModelRef>,
    ) -> Result<IndexMap<String, FieldDefinition>, TicketsError> {
        crate::manager::running()?;
        let (kind, id) = match project {
            Some(project) => references::morph(Some(project))?,
            None => (category.project_type.clone(), category.project_id),
        };
        Box::pin(fields::for_scope(kind.as_deref(), id, Some(category.id), true)).await
    }
}

/// The project row before the global one (the PHP `case when project_type is null`).
fn project_first<T>(mut rows: Vec<T>, is_project: impl Fn(&T) -> bool) -> Option<T> {
    let at = rows.iter().position(&is_project).unwrap_or(0);
    if rows.is_empty() {
        None
    } else {
        Some(rows.swap_remove(at))
    }
}

/// Tags (`tickets().tags()`).
#[derive(Debug, Clone, Copy, Default)]
pub struct Tags;

impl Tags {
    /// Creates a tag.
    ///
    /// # Errors
    ///
    /// As [`CreateTag`](crate::actions::tags::CreateTag).
    pub async fn create(&self, data: TagData) -> Result<TicketTag, TicketsError> {
        Box::pin(perform(Operation::CreateTag {
            data,
            or_existing: false,
        }))
        .await?
        .into_tag()
    }

    /// The scope's tag of this name, created when there is none.
    ///
    /// # Errors
    ///
    /// As [`CreateTag`](crate::actions::tags::CreateTag).
    pub async fn find_or_create(
        &self,
        name: impl Into<String>,
        project: Option<ModelRef>,
    ) -> Result<TicketTag, TicketsError> {
        let data = TagData {
            name: name.into(),
            color: None,
            project,
        };
        Box::pin(perform(Operation::CreateTag {
            data,
            or_existing: true,
        }))
        .await?
        .into_tag()
    }

    /// Renames a tag.
    ///
    /// # Errors
    ///
    /// As [`UpdateTag`](crate::actions::tags::UpdateTag).
    pub async fn rename(&self, tag: &TicketTag, name: impl Into<String>) -> Result<TicketTag, TicketsError> {
        self.update(
            tag,
            UpdateTag {
                name: Some(name.into()),
                color: None,
            },
        )
        .await
    }

    /// Changes (or clears) a tag's colour.
    ///
    /// # Errors
    ///
    /// As [`UpdateTag`](crate::actions::tags::UpdateTag).
    pub async fn recolor(&self, tag: &TicketTag, color: Option<String>) -> Result<TicketTag, TicketsError> {
        self.update(
            tag,
            UpdateTag {
                name: None,
                color: Some(color),
            },
        )
        .await
    }

    /// Changes a tag.
    ///
    /// # Errors
    ///
    /// As [`UpdateTag`](crate::actions::tags::UpdateTag).
    pub async fn update(&self, tag: &TicketTag, data: UpdateTag) -> Result<TicketTag, TicketsError> {
        Box::pin(perform(Operation::UpdateTag { tag: tag.clone(), data }))
            .await?
            .into_tag()
    }

    /// Deletes a tag (untagging its tickets).
    ///
    /// # Errors
    ///
    /// As [`DeleteTag`](crate::actions::tags::DeleteTag).
    pub async fn delete(&self, tag: &TicketTag) -> Result<TicketTag, TicketsError> {
        Box::pin(perform(Operation::DeleteTag {
            tag: tag.clone(),
            by: None,
        }))
        .await?
        .into_tag()
    }

    /// The live tag `id`.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn find(&self, id: i64) -> Result<Option<TicketTag>, TicketsError> {
        crate::manager::running()?;
        Ok(TicketTag::query()
            .filter(TicketTag::id.eq(id))
            .filter(TicketTag::kept())
            .first()
            .await?)
    }

    /// The live tag of this name or slug: the project's over a global one (global only
    /// without a project).
    ///
    /// # Errors
    ///
    /// A database error or a bad project key.
    pub async fn find_by_slug(
        &self,
        slug: &str,
        project: Option<&ModelRef>,
    ) -> Result<Option<TicketTag>, TicketsError> {
        crate::manager::running()?;
        let (kind, id) = references::morph(project)?;
        let scope = visible_in(kind.as_deref(), id);
        let found = TicketTag::query()
            .filter(TicketTag::slug.eq(tags::slug(slug)))
            .filter(TicketTag::kept())
            .filter(scope)
            .get()
            .await?;
        Ok(project_first(found, |tag| tag.project_type.is_some()))
    }

    /// The live tags, by name: the global ones, plus the project's.
    ///
    /// # Errors
    ///
    /// A database error or a bad project key.
    pub async fn all(&self, project: Option<&ModelRef>) -> Result<Vec<TicketTag>, TicketsError> {
        crate::manager::running()?;
        let (kind, id) = references::morph(project)?;
        let scope = visible_in(kind.as_deref(), id);
        Ok(TicketTag::query()
            .filter(TicketTag::kept())
            .filter(scope)
            .order_by(TicketTag::name.asc())
            .get()
            .await?)
    }
}

/// Guest requesters (`tickets().guests()`).
#[derive(Debug, Clone, Copy, Default)]
pub struct Guests;

impl Guests {
    /// The guest the contact fields identify, created or filled in.
    ///
    /// # Errors
    ///
    /// As [`ResolveGuest`](crate::actions::guests::ResolveGuest).
    pub async fn resolve(&self, fields: GuestData) -> Result<TicketGuest, TicketsError> {
        Box::pin(perform(Operation::ResolveGuest(fields))).await?.into_guest()
    }

    /// The live guest the contact fields identify, without creating one.
    ///
    /// # Errors
    ///
    /// A bad guest-field configuration or a database error.
    pub async fn find(&self, fields: &GuestData) -> Result<Option<TicketGuest>, TicketsError> {
        crate::manager::running()?;
        let definitions = guests::fields()?;
        let values: IndexMap<String, serde_json::Value> = fields
            .fields
            .iter()
            .filter_map(|(name, value)| {
                definitions
                    .get(name)
                    .map(|field| (name.clone(), field.normalise(value)))
            })
            .collect();
        let guest = Box::pin(guests::matching(&values, &definitions, false)).await?;
        Ok(guest.filter(|guest| guest.deleted_at.is_none()))
    }

    /// Changes a guest's contact fields.
    ///
    /// # Errors
    ///
    /// As [`UpdateGuest`](crate::actions::guests::UpdateGuest).
    pub async fn update(&self, guest: &TicketGuest, fields: GuestData) -> Result<TicketGuest, TicketsError> {
        Box::pin(perform(Operation::UpdateGuest {
            guest: guest.clone(),
            data: fields,
        }))
        .await?
        .into_guest()
    }

    /// A temporary link `guest` (default: the ticket's guest requester) opens the ticket with.
    ///
    /// # Errors
    ///
    /// As [`IssueGuestLink`](crate::actions::guests::IssueGuestLink).
    pub async fn link_for(&self, ticket: &Ticket, guest: Option<&TicketGuest>) -> Result<String, TicketsError> {
        let guest = guest.map(|guest| ModelRef::new(<TicketGuest as laravel::model::Model>::META.morph, guest.id));
        Box::pin(perform(Operation::IssueGuestLink {
            ticket: ticket.clone(),
            guest,
        }))
        .await?
        .into_url()
    }

    /// Moves a guest's tickets and watches to a user who registered; returns how many tickets
    /// moved.
    ///
    /// # Errors
    ///
    /// As [`ConvertGuest`](crate::actions::guests::ConvertGuest).
    pub async fn convert(&self, guest: &TicketGuest, user: ModelRef) -> Result<u64, TicketsError> {
        Box::pin(perform(Operation::ConvertGuest {
            guest: guest.clone(),
            user,
            by: None,
        }))
        .await?
        .into_count()
    }
}
