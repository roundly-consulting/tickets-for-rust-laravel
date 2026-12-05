//! Tags.

pub mod attach_tags;
pub mod create_tag;
pub mod delete_tag;
pub mod detach_tags;
pub mod sync_tags;
pub mod update_tag;

pub use attach_tags::AttachTags;
pub use create_tag::CreateTag;
pub use delete_tag::DeleteTag;
pub use detach_tags::DetachTags;
pub use sync_tags::SyncTags;
pub use update_tag::UpdateTag;
