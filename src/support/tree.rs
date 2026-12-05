//! The category tree (the PHP `CategoryTree`): a category's ancestor chain (cycle-safe and
//! depth-capped), the nearest value up the chain, and descendants.

use crate::config::TicketsConfig;
use crate::error::TicketsError;
use crate::models::TicketCategory;

pub(crate) fn max_depth() -> usize {
    TicketsConfig::current().max_category_depth().unwrap_or(5)
}

/// The live category `id`, or `category.not_found`.
pub(crate) async fn resolve(id: i64) -> Result<TicketCategory, TicketsError> {
    TicketCategory::query()
        .filter(TicketCategory::id.eq(id))
        .filter(TicketCategory::kept())
        .first()
        .await?
        .ok_or_else(|| not_found(id))
}

/// `category.not_found` for `id` (the PHP `InvalidCategoryException::notFound`, a 422).
pub(crate) fn not_found(id: i64) -> TicketsError {
    TicketsError::InvalidCategory {
        key_message: "category.not_found",
        max: 0,
        value: id.to_string(),
    }
}

/// The category and its ancestors, nearest first (trashed ancestors included).
pub(crate) async fn chain(category: &TicketCategory) -> Result<Vec<TicketCategory>, TicketsError> {
    let mut chain = vec![category.clone()];
    let mut seen = vec![category.id];
    let limit = max_depth() + 1;
    let mut current = category.clone();
    while let Some(parent_id) = current.parent_id {
        if chain.len() >= limit {
            break;
        }
        let Some(parent) = TicketCategory::query().find(parent_id).await? else {
            break;
        };
        if seen.contains(&parent.id) {
            break;
        }
        seen.push(parent.id);
        chain.push(parent.clone());
        current = parent;
    }
    Ok(chain)
}

/// The keys of the category's chain.
pub(crate) async fn chain_ids(category_id: Option<i64>) -> Result<Vec<i64>, TicketsError> {
    let Some(id) = category_id else {
        return Ok(Vec::new());
    };
    let Some(category) = TicketCategory::query().find(id).await? else {
        return Ok(Vec::new());
    };
    Ok(Box::pin(chain(&category)).await?.iter().map(|node| node.id).collect())
}

/// The first value `pick` finds up the chain.
pub(crate) async fn nearest<T>(
    category: &TicketCategory,
    pick: impl Fn(&TicketCategory) -> Option<T>,
) -> Result<Option<T>, TicketsError> {
    Ok(Box::pin(chain(category)).await?.iter().find_map(pick))
}

/// The live descendants' keys of category `id` (depth-capped).
pub(crate) async fn descendant_ids(id: i64) -> Result<Vec<i64>, TicketsError> {
    let mut found: Vec<i64> = Vec::new();
    let mut level = vec![id];
    for _ in 0..max_depth() {
        if level.is_empty() {
            break;
        }
        let children: Vec<i64> = TicketCategory::query()
            .filter(TicketCategory::parent_id.is_in(level.clone()))
            .filter(TicketCategory::kept())
            .pluck(TicketCategory::id)
            .await?;
        level = children
            .into_iter()
            .filter(|child| *child != id && !found.contains(child))
            .collect();
        found.extend(level.iter().copied());
    }
    Ok(found)
}

/// How many levels sit below the category.
pub(crate) async fn height(category: &TicketCategory) -> Result<usize, TicketsError> {
    let max = max_depth();
    let mut height = 0;
    let mut level = vec![category.id];
    while height <= max {
        level = TicketCategory::query()
            .filter(TicketCategory::parent_id.is_in(level.clone()))
            .filter(TicketCategory::kept())
            .pluck(TicketCategory::id)
            .await?;
        if level.is_empty() {
            return Ok(height);
        }
        height += 1;
    }
    Ok(height)
}
