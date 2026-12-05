//! The ticket handle's sub-handles: watchers, tags, links, attachments, fields.

use indexmap::IndexMap;
use media_library_for_rust_laravel::Media;
use media_library_for_rust_laravel::data::AddMedia;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::Value;

use super::handle::TicketHandle;
use super::perform;
use crate::data::{TagInput, TicketLinkView};
use crate::enums::LinkType;
use crate::error::TicketsError;
use crate::models::{Ticket, TicketLink, TicketTag, TicketWatcher};
use crate::operation::Operation;
use crate::support::fields::FieldDefinition;
use crate::support::{actor, attachments, fields, tagging, visibility};

macro_rules! part {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Debug, Clone)]
        pub struct $name {
            handle: TicketHandle,
        }

        impl $name {
            pub(crate) const fn new(handle: TicketHandle) -> Self {
                Self { handle }
            }

            /// The ticket, as of the last call.
            #[must_use]
            pub const fn ticket(&self) -> &Ticket {
                &self.handle.ticket
            }

            async fn run(&mut self, operation: Operation) -> Result<&mut Self, TicketsError> {
                Box::pin(perform(operation)).await?;
                self.handle.refresh().await?;
                Ok(self)
            }
        }
    };
}

part!(
    /// A ticket's watchers.
    TicketWatchers
);
part!(
    /// A ticket's tags.
    TicketTags
);
part!(
    /// A ticket's links.
    TicketLinks
);
part!(
    /// A ticket's attachments.
    TicketAttachments
);
part!(
    /// A ticket's custom field values.
    TicketFields
);

impl TicketWatchers {
    /// Adds a watcher.
    ///
    /// # Errors
    ///
    /// As [`AddWatcher`](crate::actions::watchers::AddWatcher).
    pub async fn add(&mut self, watcher: ModelRef) -> Result<&mut Self, TicketsError> {
        let (ticket, acting) = (self.handle.ticket.clone(), self.handle.acting.clone());
        self.run(Operation::AddWatcher {
            ticket,
            watcher,
            acting,
        })
        .await
    }

    /// Removes a watcher.
    ///
    /// # Errors
    ///
    /// As [`RemoveWatcher`](crate::actions::watchers::RemoveWatcher).
    pub async fn remove(&mut self, watcher: ModelRef) -> Result<&mut Self, TicketsError> {
        let (ticket, acting) = (self.handle.ticket.clone(), self.handle.acting.clone());
        self.run(Operation::RemoveWatcher {
            ticket,
            watcher,
            acting,
        })
        .await
    }

    fn me(&self) -> Result<ModelRef, TicketsError> {
        actor::resolve(self.handle.acting.by.clone(), self.handle.acting.system).ok_or(TicketsError::WatcherNoActor)
    }

    /// The acting user starts watching.
    ///
    /// # Errors
    ///
    /// [`TicketsError::WatcherNoActor`], or as [`add`](Self::add).
    pub async fn watch(&mut self) -> Result<&mut Self, TicketsError> {
        let me = self.me()?;
        self.add(me).await
    }

    /// The acting user stops watching.
    ///
    /// # Errors
    ///
    /// [`TicketsError::WatcherNoActor`], or as [`remove`](Self::remove).
    pub async fn unwatch(&mut self) -> Result<&mut Self, TicketsError> {
        let me = self.me()?;
        self.remove(me).await
    }

    /// Whether `watcher` watches the ticket.
    pub async fn has(&self, watcher: &ModelRef) -> bool {
        Box::pin(visibility::is_watcher(watcher, &self.handle.ticket)).await
    }

    /// Every watch row, oldest first.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn all(&self) -> Result<Vec<TicketWatcher>, TicketsError> {
        Ok(TicketWatcher::query()
            .filter(TicketWatcher::ticket_id.eq(self.handle.ticket.id))
            .order_by(TicketWatcher::id.asc())
            .get()
            .await?)
    }
}

impl TicketTags {
    /// Attaches tags (names create missing ones when free-form tags are on).
    ///
    /// # Errors
    ///
    /// As [`AttachTags`](crate::actions::tags::AttachTags).
    pub async fn attach<T: Into<TagInput>>(
        &mut self,
        tags: impl IntoIterator<Item = T>,
    ) -> Result<&mut Self, TicketsError> {
        let (ticket, acting) = (self.handle.ticket.clone(), self.handle.acting.clone());
        let tags = tags.into_iter().map(Into::into).collect();
        self.run(Operation::AttachTags { ticket, tags, acting }).await
    }

    /// Detaches tags.
    ///
    /// # Errors
    ///
    /// As [`DetachTags`](crate::actions::tags::DetachTags).
    pub async fn detach<T: Into<TagInput>>(
        &mut self,
        tags: impl IntoIterator<Item = T>,
    ) -> Result<&mut Self, TicketsError> {
        let (ticket, acting) = (self.handle.ticket.clone(), self.handle.acting.clone());
        let tags = tags.into_iter().map(Into::into).collect();
        self.run(Operation::DetachTags { ticket, tags, acting }).await
    }

    /// Makes `tags` the ticket's whole tag set.
    ///
    /// # Errors
    ///
    /// As [`SyncTags`](crate::actions::tags::SyncTags).
    pub async fn sync<T: Into<TagInput>>(
        &mut self,
        tags: impl IntoIterator<Item = T>,
    ) -> Result<&mut Self, TicketsError> {
        let (ticket, acting) = (self.handle.ticket.clone(), self.handle.acting.clone());
        let tags = tags.into_iter().map(Into::into).collect();
        self.run(Operation::SyncTags { ticket, tags, acting }).await
    }

    /// The live tags, in the order they were attached.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn all(&self) -> Result<Vec<TicketTag>, TicketsError> {
        Box::pin(tagging::of(self.handle.ticket.id)).await
    }
}

impl TicketLinks {
    /// Links the ticket to `other`.
    ///
    /// # Errors
    ///
    /// As [`LinkTickets`](crate::actions::links::LinkTickets).
    pub async fn add(&mut self, other: &Ticket, kind: LinkType) -> Result<TicketLink, TicketsError> {
        let (ticket, acting) = (self.handle.ticket.clone(), self.handle.acting.clone());
        let link = Box::pin(perform(Operation::Link {
            ticket,
            related: other.clone(),
            kind,
            acting,
        }))
        .await?
        .into_link()?;
        self.handle.refresh().await?;
        Ok(link)
    }

    /// Removes the link to `other`.
    ///
    /// # Errors
    ///
    /// As [`UnlinkTickets`](crate::actions::links::UnlinkTickets).
    pub async fn remove(&mut self, other: &Ticket, kind: LinkType) -> Result<&mut Self, TicketsError> {
        let (ticket, acting) = (self.handle.ticket.clone(), self.handle.acting.clone());
        self.run(Operation::Unlink {
            ticket,
            related: other.clone(),
            kind,
            acting,
        })
        .await
    }

    /// Every link from this ticket's side, oldest first.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn all(&self) -> Result<Vec<TicketLinkView>, TicketsError> {
        let id = self.handle.ticket.id;
        let links = TicketLink::query()
            .filter(TicketLink::ticket_id.eq(id) | TicketLink::related_ticket_id.eq(id))
            .order_by(TicketLink::id.asc())
            .get()
            .await?;
        let mut views = Vec::new();
        for link in links {
            let outgoing = link.ticket_id == id;
            let other = if outgoing {
                link.related_ticket_id
            } else {
                link.ticket_id
            };
            let Some(other) = Ticket::query().filter(Ticket::kept()).find(other).await? else {
                continue;
            };
            views.push(TicketLinkView {
                link: link.id,
                ticket: other,
                kind: link.kind,
                label: if outgoing {
                    link.kind.as_str()
                } else {
                    link.kind.inverse()
                }
                .to_owned(),
                direction: if outgoing {
                    TicketLinkView::OUTGOING
                } else {
                    TicketLinkView::INCOMING
                },
            });
        }
        Ok(views)
    }
}

impl TicketAttachments {
    /// Attaches a file.
    ///
    /// # Errors
    ///
    /// As [`AddAttachment`](crate::actions::attachments::AddAttachment).
    pub async fn add(&mut self, file: AddMedia) -> Result<Media, TicketsError> {
        let (ticket, acting) = (self.handle.ticket.clone(), self.handle.acting.clone());
        let media = Box::pin(perform(Operation::AddAttachment { ticket, file, acting }))
            .await?
            .into_media()?;
        self.handle.refresh().await?;
        Ok(media)
    }

    /// Removes an attachment by its uuid.
    ///
    /// # Errors
    ///
    /// As [`RemoveAttachment`](crate::actions::attachments::RemoveAttachment).
    pub async fn remove(&mut self, media: impl Into<String>) -> Result<&mut Self, TicketsError> {
        let (ticket, acting) = (self.handle.ticket.clone(), self.handle.acting.clone());
        self.run(Operation::RemoveAttachment {
            ticket,
            media: media.into(),
            acting,
        })
        .await
    }

    /// Every attachment, the ticket's and its messages'.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn all(&self) -> Result<Vec<Media>, TicketsError> {
        Box::pin(attachments::all(&self.handle.ticket)).await
    }
}

impl TicketFields {
    /// Writes one value (a null clears).
    ///
    /// # Errors
    ///
    /// As [`SetFieldValues`](crate::actions::fields::SetFieldValues).
    pub async fn set(&mut self, key: impl Into<String>, value: impl Into<Value>) -> Result<&mut Self, TicketsError> {
        let mut values = IndexMap::new();
        values.insert(key.into(), value.into());
        self.set_many(values).await
    }

    /// Writes several values.
    ///
    /// # Errors
    ///
    /// As [`SetFieldValues`](crate::actions::fields::SetFieldValues).
    pub async fn set_many(&mut self, values: IndexMap<String, Value>) -> Result<&mut Self, TicketsError> {
        let (ticket, acting) = (self.handle.ticket.clone(), self.handle.acting.clone());
        self.run(Operation::SetFields { ticket, values, acting }).await
    }

    /// Clears values.
    ///
    /// # Errors
    ///
    /// As [`ForgetFieldValues`](crate::actions::fields::ForgetFieldValues).
    pub async fn forget<K: Into<String>>(
        &mut self,
        keys: impl IntoIterator<Item = K>,
    ) -> Result<&mut Self, TicketsError> {
        let (ticket, acting) = (self.handle.ticket.clone(), self.handle.acting.clone());
        let keys = keys.into_iter().map(Into::into).collect();
        self.run(Operation::ForgetFields { ticket, keys, acting }).await
    }

    fn owed_by(&self, actor: Option<ModelRef>) -> Option<ModelRef> {
        actor.or_else(|| {
            if self.handle.acting.system {
                None
            } else {
                self.handle.acting.by.clone()
            }
        })
    }

    /// Refuses the ticket when a required value `actor` (default: the handle's actor) owes is
    /// missing: an agent or the system owes every required field, a requester the ones they
    /// may edit. Useful before leaving a draft state.
    ///
    /// # Errors
    ///
    /// [`TicketsError::Validation`] keyed `fields.<key>`.
    pub async fn assert_required(&self, actor: Option<ModelRef>) -> Result<&Self, TicketsError> {
        Box::pin(fields::assert_required(
            &self.handle.ticket,
            self.owed_by(actor).as_ref(),
        ))
        .await?;
        Ok(self)
    }

    /// The keys of the required values `actor` owes and the ticket lacks.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn missing(&self, actor: Option<ModelRef>) -> Result<Vec<String>, TicketsError> {
        Ok(
            fields::missing_required(&self.handle.ticket, self.owed_by(actor).as_ref())
                .await?
                .into_keys()
                .collect(),
        )
    }

    /// The value of `key` (`None`: no such field, or no value).
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn get(&self, key: &str) -> Result<Option<Value>, TicketsError> {
        if !self.definitions().await?.contains_key(key) {
            return Ok(None);
        }
        Ok(Box::pin(fields::stored(&self.handle.ticket, key))
            .await?
            .filter(|value| !value.is_null()))
    }

    /// The values the ticket holds, by key.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn all(&self) -> Result<IndexMap<String, Value>, TicketsError> {
        Box::pin(fields::all(&self.handle.ticket)).await
    }

    /// The active field definitions the ticket's scope offers, by key.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn definitions(&self) -> Result<IndexMap<String, FieldDefinition>, TicketsError> {
        Box::pin(fields::for_ticket(&self.handle.ticket)).await
    }
}
