//! One ticket's handle (the PHP `TicketHandle`).

use comments_for_rust_laravel::Comment;
use laravel::time::Timestamp;
use lifecycle_for_rust_laravel::{LifecycleHandle, LifecycleSubject, TransitionResult};
use package_toolkit_for_rust_laravel::reference::ModelRef;

use super::parts::{TicketAttachments, TicketFields, TicketLinks, TicketTags, TicketWatchers};
use super::perform;
use crate::data::{MergeResult, ReplyData, Requester, TransitionData, UpdateTicket};
use crate::enums::ActivityVisibility;
use crate::error::TicketsError;
use crate::lifecycle::TicketLifecycle;
use crate::lifecycle::TicketState;
use crate::models::{Ticket, TicketActivity};
use crate::operation::{Acting, Operation};
use crate::support::{actor, comments, start};

/// Everything done to one ticket: `tickets().for_ticket(&ticket).by(agent).assign(user)`.
///
/// A mutating call refreshes [`ticket`](Self::ticket) from the database afterwards.
#[derive(Debug, Clone)]
pub struct TicketHandle {
    pub(crate) ticket: Ticket,
    pub(crate) acting: Acting,
}

impl TicketHandle {
    pub(crate) fn new(ticket: Ticket) -> Self {
        Self {
            ticket,
            acting: Acting::default(),
        }
    }

    /// Runs the following calls as `actor` (`None`: the authenticated user).
    #[must_use]
    pub fn by(mut self, actor: Option<ModelRef>) -> Self {
        self.acting = Acting {
            by: actor,
            system: false,
        };
        self
    }

    /// Runs the following calls as the system: no actor, no fallback to the authenticated user.
    #[must_use]
    pub fn as_system(mut self) -> Self {
        self.acting = Acting { by: None, system: true };
        self
    }

    /// The ticket, as of the last call.
    #[must_use]
    pub const fn ticket(&self) -> &Ticket {
        &self.ticket
    }

    pub(crate) async fn refresh(&mut self) -> Result<(), TicketsError> {
        if let Some(fresh) = Ticket::query().find(self.ticket.id).await? {
            self.ticket = fresh;
        }
        Ok(())
    }

    async fn run(&mut self, operation: Operation) -> Result<&mut Self, TicketsError> {
        Box::pin(perform(operation)).await?;
        self.refresh().await?;
        Ok(self)
    }

    fn acting(&self) -> Acting {
        self.acting.clone()
    }

    /// Changes the subject, description, priority, category, due date, requester or meta (the
    /// fields [`UpdateTicket`] carries).
    ///
    /// # Errors
    ///
    /// As [`UpdateTicket`](crate::actions::tickets::UpdateTicket).
    pub async fn update(&mut self, data: UpdateTicket) -> Result<&mut Self, TicketsError> {
        let (ticket, acting) = (self.ticket.clone(), self.acting());
        self.run(Operation::Update { ticket, data, acting }).await
    }

    /// Changes the priority.
    ///
    /// # Errors
    ///
    /// As [`ChangePriority`](crate::actions::tickets::ChangePriority).
    pub async fn prioritize(&mut self, priority: impl Into<String>) -> Result<&mut Self, TicketsError> {
        let (ticket, acting) = (self.ticket.clone(), self.acting());
        self.run(Operation::ChangePriority {
            ticket,
            priority: priority.into(),
            acting,
        })
        .await
    }

    /// Moves the ticket into a category (`None`: none).
    ///
    /// # Errors
    ///
    /// As [`ChangeCategory`](crate::actions::tickets::ChangeCategory).
    pub async fn categorize(&mut self, category: Option<i64>) -> Result<&mut Self, TicketsError> {
        let (ticket, acting) = (self.ticket.clone(), self.acting());
        self.run(Operation::ChangeCategory {
            ticket,
            category,
            acting,
        })
        .await
    }

    /// Sets (or clears) the due date.
    ///
    /// # Errors
    ///
    /// As [`SetDueDate`](crate::actions::tickets::SetDueDate).
    pub async fn due(&mut self, at: Option<Timestamp>) -> Result<&mut Self, TicketsError> {
        let (ticket, acting) = (self.ticket.clone(), self.acting());
        self.run(Operation::SetDueDate {
            ticket,
            due_at: at,
            acting,
        })
        .await
    }

    /// Hands the ticket to another requester (a party or a guest).
    ///
    /// # Errors
    ///
    /// As [`ChangeRequester`](crate::actions::tickets::ChangeRequester).
    pub async fn change_requester(&mut self, requester: Requester) -> Result<&mut Self, TicketsError> {
        let (ticket, acting) = (self.ticket.clone(), self.acting());
        self.run(Operation::ChangeRequester {
            ticket,
            requester,
            acting,
        })
        .await
    }

    /// Assigns the ticket.
    ///
    /// # Errors
    ///
    /// As [`AssignTicket`](crate::actions::assignment::AssignTicket).
    pub async fn assign(&mut self, assignee: ModelRef) -> Result<&mut Self, TicketsError> {
        let (ticket, acting) = (self.ticket.clone(), self.acting());
        self.run(Operation::Assign {
            ticket,
            assignee,
            acting,
        })
        .await
    }

    /// Clears the assignee.
    ///
    /// # Errors
    ///
    /// As [`UnassignTicket`](crate::actions::assignment::UnassignTicket).
    pub async fn unassign(&mut self) -> Result<&mut Self, TicketsError> {
        let (ticket, acting) = (self.ticket.clone(), self.acting());
        self.run(Operation::Unassign { ticket, acting }).await
    }

    /// Assigns the ticket to the acting user.
    ///
    /// # Errors
    ///
    /// As [`ClaimTicket`](crate::actions::assignment::ClaimTicket).
    pub async fn claim(&mut self) -> Result<&mut Self, TicketsError> {
        let (ticket, acting) = (self.ticket.clone(), self.acting());
        self.run(Operation::Claim { ticket, acting }).await
    }

    /// Merges this ticket into `target`.
    ///
    /// # Errors
    ///
    /// As [`MergeTickets`](crate::actions::merge::MergeTickets).
    pub async fn merge_into(&mut self, target: &Ticket, reason: Option<String>) -> Result<MergeResult, TicketsError> {
        let (source, acting) = (self.ticket.clone(), self.acting());
        let result = perform(Operation::Merge {
            source,
            target: target.clone(),
            reason,
            acting,
        })
        .await?
        .into_merge()?;
        self.refresh().await?;
        Ok(result)
    }

    /// Its watchers.
    #[must_use]
    pub fn watchers(&self) -> TicketWatchers {
        TicketWatchers::new(self.clone())
    }

    /// Its tags.
    #[must_use]
    pub fn tags(&self) -> TicketTags {
        TicketTags::new(self.clone())
    }

    /// Its links to other tickets.
    #[must_use]
    pub fn links(&self) -> TicketLinks {
        TicketLinks::new(self.clone())
    }

    /// Its attachments.
    #[must_use]
    pub fn attachments(&self) -> TicketAttachments {
        TicketAttachments::new(self.clone())
    }

    /// Its custom field values.
    #[must_use]
    pub fn fields(&self) -> TicketFields {
        TicketFields::new(self.clone())
    }

    /// Soft deletes the ticket.
    ///
    /// # Errors
    ///
    /// As [`DeleteTicket`](crate::actions::tickets::DeleteTicket).
    pub async fn delete(&mut self) -> Result<&mut Self, TicketsError> {
        let (ticket, acting) = (self.ticket.clone(), self.acting());
        self.run(Operation::Delete { ticket, acting }).await
    }

    /// Restores a soft-deleted ticket.
    ///
    /// # Errors
    ///
    /// As [`RestoreTicket`](crate::actions::tickets::RestoreTicket).
    pub async fn restore(&mut self) -> Result<&mut Self, TicketsError> {
        let (ticket, acting) = (self.ticket.clone(), self.acting());
        self.run(Operation::Restore { ticket, acting }).await
    }

    /// Applies a named lifecycle transition.
    ///
    /// # Errors
    ///
    /// As [`TransitionTicket`](crate::actions::tickets::TransitionTicket).
    pub async fn transition(&mut self, data: TransitionData) -> Result<TransitionResult, TicketsError> {
        let (ticket, acting) = (self.ticket.clone(), self.acting());
        let result = Box::pin(perform(Operation::Transition { ticket, data, acting }))
            .await?
            .into_transition()?;
        self.refresh().await?;
        Ok(result)
    }

    fn lifecycle(&self) -> LifecycleHandle {
        let handle = self.ticket.lifecycle(Some("status"));
        if self.acting.system {
            return handle.as_system();
        }
        match actor::resolve(self.acting.by.clone(), false) {
            Some(by) => handle.by_ref(by),
            None => handle,
        }
    }

    /// Whether `transition` may apply now (guards, policy and open blockers of `start`).
    ///
    /// # Errors
    ///
    /// A lifecycle or database error.
    pub async fn can(&self, transition: &str) -> Result<bool, TicketsError> {
        Ok(self.lifecycle().can(transition).await? && !start::refuse(&self.ticket, transition).await?)
    }

    /// The transitions that may apply now.
    ///
    /// # Errors
    ///
    /// A lifecycle or database error.
    pub async fn allowed_transitions(&self) -> Result<Vec<String>, TicketsError> {
        let mut names = Vec::new();
        for transition in self.lifecycle().allowed_transitions(false).await? {
            if !start::refuse(&self.ticket, &transition.name).await? {
                names.push(transition.name);
            }
        }
        Ok(names)
    }

    /// The transitions that may apply now, with their labels and inputs (the API's list).
    pub(crate) async fn available_transitions(
        &self,
    ) -> Result<Vec<lifecycle_for_rust_laravel::data::AvailableTransition>, TicketsError> {
        let mut available = Vec::new();
        for transition in self.lifecycle().allowed_transitions(false).await? {
            if !start::refuse(&self.ticket, &transition.name).await? {
                available.push(transition);
            }
        }
        Ok(available)
    }

    /// The current state of the ticket lifecycle in use.
    ///
    /// # Errors
    ///
    /// [`TicketsError::Framework`] when the stored state is not a state of that lifecycle.
    pub async fn status(&self) -> Result<TicketState, TicketsError> {
        let state = self.lifecycle().state().await?;
        TicketState::of(&state).ok_or_else(|| {
            TicketsError::Framework(laravel::Error::msg(crate::error::message(
                "lifecycle.state_not_ticket_state",
                &[("state", &state)],
            )))
        })
    }

    async fn named(&mut self, name: &str, reason: Option<String>) -> Result<&mut Self, TicketsError> {
        let mut data = TransitionData::new(name);
        data.reason = reason;
        self.transition(data).await?;
        Ok(self)
    }

    /// `start`.
    ///
    /// # Errors
    ///
    /// As [`transition`](Self::transition).
    pub async fn start(&mut self) -> Result<&mut Self, TicketsError> {
        self.named(TicketLifecycle::START, None).await
    }

    /// `wait`.
    ///
    /// # Errors
    ///
    /// As [`transition`](Self::transition).
    pub async fn wait(&mut self) -> Result<&mut Self, TicketsError> {
        self.named(TicketLifecycle::WAIT, None).await
    }

    /// `hold`, with its required reason.
    ///
    /// # Errors
    ///
    /// As [`transition`](Self::transition).
    pub async fn hold(&mut self, reason: impl Into<String>) -> Result<&mut Self, TicketsError> {
        self.named(TicketLifecycle::HOLD, Some(reason.into())).await
    }

    /// `resume`.
    ///
    /// # Errors
    ///
    /// As [`transition`](Self::transition).
    pub async fn resume(&mut self) -> Result<&mut Self, TicketsError> {
        self.named(TicketLifecycle::RESUME, None).await
    }

    /// `resolve`, with an optional resolution in the payload.
    ///
    /// # Errors
    ///
    /// As [`transition`](Self::transition).
    pub async fn resolve(&mut self, resolution: Option<String>) -> Result<&mut Self, TicketsError> {
        let mut data = TransitionData::new(TicketLifecycle::RESOLVE);
        if let Some(resolution) = resolution {
            data = data.with("resolution", resolution);
        }
        self.transition(data).await?;
        Ok(self)
    }

    /// `reopen`.
    ///
    /// # Errors
    ///
    /// As [`transition`](Self::transition).
    pub async fn reopen(&mut self, reason: Option<String>) -> Result<&mut Self, TicketsError> {
        self.named(TicketLifecycle::REOPEN, reason).await
    }

    /// `close`.
    ///
    /// # Errors
    ///
    /// As [`transition`](Self::transition).
    pub async fn close(&mut self, reason: Option<String>) -> Result<&mut Self, TicketsError> {
        self.named(TicketLifecycle::CLOSE, reason).await
    }

    /// `dismiss`, with its required reason.
    ///
    /// # Errors
    ///
    /// As [`transition`](Self::transition).
    pub async fn dismiss(&mut self, reason: impl Into<String>) -> Result<&mut Self, TicketsError> {
        self.named(TicketLifecycle::DISMISS, Some(reason.into())).await
    }

    /// Posts a public reply, optionally applying `transition` when it publishes.
    ///
    /// # Errors
    ///
    /// As [`PostReply`](crate::actions::conversation::PostReply).
    pub async fn reply(
        &mut self,
        data: ReplyData,
        transition: Option<TransitionData>,
    ) -> Result<Comment, TicketsError> {
        let (ticket, acting) = (self.ticket.clone(), self.acting());
        let comment = Box::pin(perform(Operation::Reply {
            ticket,
            data,
            transition,
            acting,
        }))
        .await?
        .into_comment()?;
        self.refresh().await?;
        Ok(comment)
    }

    /// Posts an internal note.
    ///
    /// # Errors
    ///
    /// As [`PostNote`](crate::actions::conversation::PostNote).
    pub async fn note(&mut self, data: ReplyData) -> Result<Comment, TicketsError> {
        let (ticket, acting) = (self.ticket.clone(), self.acting());
        let comment = Box::pin(perform(Operation::Note { ticket, data, acting }))
            .await?
            .into_comment()?;
        self.refresh().await?;
        Ok(comment)
    }

    /// Edits a message.
    ///
    /// # Errors
    ///
    /// As [`UpdateComment`](crate::actions::conversation::UpdateComment).
    pub async fn edit_comment(&mut self, comment: &Comment, body: impl Into<String>) -> Result<Comment, TicketsError> {
        let (ticket, acting) = (self.ticket.clone(), self.acting());
        let operation = Operation::UpdateComment {
            ticket,
            comment: comment.clone(),
            body: body.into(),
            acting,
        };
        let comment = Box::pin(perform(operation)).await?.into_comment()?;
        self.refresh().await?;
        Ok(comment)
    }

    /// Deletes a message.
    ///
    /// # Errors
    ///
    /// As [`DeleteComment`](crate::actions::conversation::DeleteComment).
    pub async fn delete_comment(&mut self, comment: &Comment) -> Result<&mut Self, TicketsError> {
        let (ticket, acting) = (self.ticket.clone(), self.acting());
        self.run(Operation::DeleteComment {
            ticket,
            comment: comment.clone(),
            acting,
        })
        .await
    }

    /// The conversation, oldest first: the published public messages, or (`internal`) every
    /// message, notes and held ones included.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn thread(&self, internal: bool) -> Result<Vec<Comment>, TicketsError> {
        let mut query = comments_for_rust_laravel::for_subject(&self.ticket.reference_ref());
        if !internal {
            query = query.visible();
        }
        let all = query
            .builder()?
            .order_by(Comment::created_at.asc())
            .order_by(Comment::id.asc())
            .get()
            .await?;
        Ok(if internal {
            all
        } else {
            all.into_iter()
                .filter(|comment| !comments::is_internal(comment))
                .collect()
        })
    }

    /// The activity log, oldest first: the public entries, or (`internal`) all of them.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn activity(&self, internal: bool) -> Result<Vec<TicketActivity>, TicketsError> {
        let mut query = TicketActivity::query().filter(TicketActivity::ticket_id.eq(self.ticket.id));
        if !internal {
            query = query.filter(TicketActivity::visibility.eq(ActivityVisibility::Public));
        }
        Ok(query
            .order_by(TicketActivity::occurred_at.asc())
            .order_by(TicketActivity::id.asc())
            .get()
            .await?)
    }

    /// A temporary link the guest opens this ticket with: for its guest requester by default,
    /// or for one of its guest watchers.
    ///
    /// # Errors
    ///
    /// As [`IssueGuestLink`](crate::actions::guests::IssueGuestLink).
    pub async fn guest_link(&self, guest: Option<ModelRef>) -> Result<String, TicketsError> {
        Box::pin(perform(Operation::IssueGuestLink {
            ticket: self.ticket.clone(),
            guest,
        }))
        .await?
        .into_url()
    }

    /// Voids every guest link issued so far.
    ///
    /// # Errors
    ///
    /// As [`RevokeGuestAccess`](crate::actions::guests::RevokeGuestAccess).
    pub async fn revoke_guest_access(&mut self) -> Result<&mut Self, TicketsError> {
        let (ticket, acting) = (self.ticket.clone(), self.acting());
        self.run(Operation::RevokeGuestAccess { ticket, acting }).await
    }
}
