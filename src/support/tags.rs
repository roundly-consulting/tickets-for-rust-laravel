//! Tag input (the PHP `TagInput`): names, colours, slugs and scope lookups.

use laravel::db::Condition;
use regex::Regex;
use std::sync::LazyLock;

use crate::error::TicketsError;
use crate::models::TicketTag;

static COLOR: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"(?i)^#[0-9a-f]{6}$").ok());

fn invalid(key_message: &'static str, value: &str) -> TicketsError {
    TicketsError::InvalidTag {
        key_message,
        value: value.to_owned(),
    }
}

/// A valid tag name: trimmed, 1–64 characters, with a non-empty slug.
pub(crate) fn name(name: &str) -> Result<String, TicketsError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 64 || slug(name).is_empty() {
        return Err(invalid("tag.invalid_name", name));
    }
    Ok(name.to_owned())
}

/// A valid colour, lower case (`None` stays `None`).
pub(crate) fn color(color: Option<&str>) -> Result<Option<String>, TicketsError> {
    let Some(color) = color else {
        return Ok(None);
    };
    if !COLOR.as_ref().is_some_and(|pattern| pattern.is_match(color)) {
        return Err(invalid("tag.invalid_color", color));
    }
    Ok(Some(color.to_lowercase()))
}

/// The longest stored tag slug (the model's slug definition).
pub(crate) const SLUG_LENGTH: usize = 80;

/// The slug a tag of this name has: as the sluggable package makes it, cut where the stored slug
/// is cut, so a name that transliterates long (64 × `щ`) still finds its tag.
pub(crate) fn slug(name: &str) -> String {
    use sluggable_for_rust_laravel::SluggableApi;
    let slug = sluggable_for_rust_laravel::SluggableManager
        .slugify(name, None, None)
        .unwrap_or_default();
    let separator = if laravel::context::Context::current().is_some() {
        laravel::config()
            .get::<sluggable_for_rust_laravel::SluggableConfig>()
            .map_or_else(|| "-".to_owned(), |config| config.separator.clone())
    } else {
        "-".to_owned()
    };
    sluggable_for_rust_laravel::truncate(&slug, SLUG_LENGTH, &separator)
}

/// The condition keeping tags of the scope (`None`: global tags).
pub(crate) fn in_scope(project_type: Option<&str>, project_id: Option<crate::keys::HostKey>) -> Condition {
    match (project_type, project_id) {
        (Some(kind), Some(id)) => TicketTag::project_type.eq(kind.to_owned()) & TicketTag::project_id.eq(id),
        _ => TicketTag::project_type.is_null(),
    }
}

/// The tag (trashed included) of the scope whose slug the name makes.
///
/// Called under the `lock:tags` advisory row, and a locking read: on MySQL's REPEATABLE READ a
/// plain read would see the snapshot an earlier read of the transaction opened (before the wait
/// on the lock) and miss a tag the lock's previous holder just committed.
pub(crate) async fn find(
    name: &str,
    project_type: Option<&str>,
    project_id: Option<crate::keys::HostKey>,
) -> Result<Option<TicketTag>, TicketsError> {
    Ok(TicketTag::query()
        .filter(in_scope(project_type, project_id))
        .filter(TicketTag::slug.eq(slug(name)))
        .lock_for_update()
        .first()
        .await?)
}

/// Whether the tag may be put on the ticket: global, or of the ticket's project.
pub(crate) fn fits(tag: &TicketTag, scope: (Option<&str>, Option<crate::keys::HostKey>)) -> bool {
    tag.project_type.is_none() || (tag.project_type.as_deref() == scope.0 && tag.project_id == scope.1)
}
