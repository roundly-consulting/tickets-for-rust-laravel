//! The ticket statuses as a lifecycle definition (the PHP twin's `TicketLifecycle`): the
//! states, the named transitions, auto-close through the Resolved state's TTL, and the
//! transitions each automation runs.

use lifecycle_for_rust_laravel::definition::Ttl;
use lifecycle_for_rust_laravel::{Definition, Interval, LifecycleBuilder};
use serde_json::Value;

use crate::config::TicketsConfig;
use crate::enums::{Automation, StatusCategory, TicketStatus};

/// The shipped ticket lifecycle, attached to [`Ticket`](crate::Ticket)'s `status` column.
#[derive(Debug, Clone, Copy, Default)]
pub struct TicketLifecycle;

impl TicketLifecycle {
    /// New → open (the `assigned` automation).
    pub const OPEN: &'static str = "open";
    /// Work starts.
    pub const START: &'static str = "start";
    /// Wait for the requester.
    pub const WAIT: &'static str = "wait";
    /// Put on hold (a reason is required).
    pub const HOLD: &'static str = "hold";
    /// Back to open from waiting or hold.
    pub const RESUME: &'static str = "resume";
    /// Resolve.
    pub const RESOLVE: &'static str = "resolve";
    /// Reopen a resolved ticket.
    pub const REOPEN: &'static str = "reopen";
    /// Close a resolved ticket.
    pub const CLOSE: &'static str = "close";
    /// Close without resolving (spam, merged; a reason is required).
    pub const DISMISS: &'static str = "dismiss";

    /// The transition an automation runs (`None`: the automation is off).
    #[must_use]
    pub const fn automation(hook: Automation) -> Option<&'static str> {
        Some(match hook {
            Automation::Assigned => Self::OPEN,
            Automation::RequesterReplied => Self::RESUME,
            Automation::RequesterReopened => Self::REOPEN,
            Automation::AutoClose => Self::CLOSE,
            Automation::Merged => Self::DISMISS,
        })
    }

    /// The status category of the stored state `state`.
    #[must_use]
    pub fn category(state: &str) -> Option<StatusCategory> {
        TicketStatus::parse(state).map(TicketStatus::category)
    }

    /// The stored states in `categories`.
    #[must_use]
    pub fn states_in(categories: &[StatusCategory]) -> Vec<String> {
        TicketStatus::ALL
            .iter()
            .filter(|status| categories.contains(&status.category()))
            .map(|status| status.as_str().to_owned())
            .collect()
    }

    /// The stored state transition `name` leads to.
    #[must_use]
    pub fn target(name: &str) -> Option<&'static str> {
        Some(match name {
            Self::OPEN | Self::RESUME | Self::REOPEN => "open",
            Self::START => "in_progress",
            Self::WAIT => "pending",
            Self::HOLD => "on_hold",
            Self::RESOLVE => "resolved",
            Self::CLOSE | Self::DISMISS => "closed",
            _ => return None,
        })
    }

    /// Every transition name.
    pub const TRANSITIONS: [&'static str; 9] = [
        Self::OPEN,
        Self::START,
        Self::WAIT,
        Self::HOLD,
        Self::RESUME,
        Self::RESOLVE,
        Self::REOPEN,
        Self::CLOSE,
        Self::DISMISS,
    ];
}

fn resolution(payload: &lifecycle_for_rust_laravel::Payload) -> lifecycle_for_rust_laravel::data::FieldErrors {
    let mut errors = lifecycle_for_rust_laravel::data::FieldErrors::new();
    match payload.get("resolution") {
        None | Some(Value::Null) => {}
        Some(Value::String(text)) if text.chars().count() <= 5000 => {}
        Some(Value::String(_)) => {
            errors.insert(
                "resolution".to_owned(),
                vec!["The resolution field must not be greater than 5000 characters.".to_owned()],
            );
        }
        Some(_) => {
            errors.insert(
                "resolution".to_owned(),
                vec!["The resolution field must be a string.".to_owned()],
            );
        }
    }
    errors
}

impl Definition for TicketLifecycle {
    fn name(&self) -> String {
        "TicketLifecycle".to_owned()
    }

    fn define(&self, lifecycle: &mut LifecycleBuilder) {
        use TicketStatus::{Closed, InProgress, New, OnHold, Open, Pending, Resolved};
        lifecycle.label("Ticket");
        lifecycle.states_of::<TicketStatus>().initial(New).terminal([Closed]);
        // Auto-close: lifecycle's sweep applies `close` once the TTL passes. The TTL is read when
        // a ticket enters Resolved (a config change affects later resolutions only); `off` never
        // expires.
        lifecycle
            .state(Resolved)
            .stamps(["resolved_at"])
            .ttl_with(|_subject| {
                let after = TicketsConfig::current().auto_close().ok().flatten()?;
                Interval::parse(&after.to_iso()).ok().map(Ttl::After)
            })
            .expires_via(Self::CLOSE);
        lifecycle.state(Closed).stamps(["closed_at"]);
        lifecycle.transition(Self::OPEN).from([New]).to(Open).allow_system();
        lifecycle
            .transition(Self::START)
            .from([New, Open, Pending, OnHold])
            .to(InProgress);
        lifecycle
            .transition(Self::WAIT)
            .from([New, Open, InProgress])
            .to(Pending);
        lifecycle
            .transition(Self::HOLD)
            .from([New, Open, InProgress])
            .to(OnHold)
            .requires_reason();
        lifecycle
            .transition(Self::RESUME)
            .from([Pending, OnHold])
            .to(Open)
            .allow_system();
        lifecycle
            .transition(Self::RESOLVE)
            .from([New, Open, InProgress, Pending, OnHold])
            .to(Resolved)
            .payload_fields(["resolution"])
            .validate_payload(resolution);
        lifecycle
            .transition(Self::REOPEN)
            .from([Resolved])
            .to(Open)
            .allow_system();
        lifecycle
            .transition(Self::CLOSE)
            .from([Resolved])
            .to(Closed)
            .allow_system();
        // Covers Resolved too, so a resolved ticket can still be merged (or dismissed as spam).
        lifecycle
            .transition(Self::DISMISS)
            .from([New, Open, InProgress, Pending, OnHold, Resolved])
            .to(Closed)
            .requires_reason()
            .allow_system();
    }
}

/// The status category of an optional stored state.
pub(crate) fn category(state: Option<&str>) -> Option<StatusCategory> {
    state.and_then(TicketLifecycle::category)
}
