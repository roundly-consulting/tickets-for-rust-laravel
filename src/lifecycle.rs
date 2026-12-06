//! The ticket statuses as a lifecycle definition (the PHP twin's `TicketLifecycle`): the
//! states, the named transitions, auto-close through the Resolved state's TTL, and the
//! transitions each automation runs. A host swaps it with
//! [`TicketsServiceProvider::lifecycle`](crate::TicketsServiceProvider::lifecycle) (the PHP
//! `tickets.lifecycle`).

use std::sync::{Arc, LazyLock, RwLock};

use enums_for_rust_laravel::Helpers as _;
use lifecycle_for_rust_laravel::definition::CompiledDefinition;
use lifecycle_for_rust_laravel::definition::Ttl;
use lifecycle_for_rust_laravel::{Definition, Interval, LifecycleBuilder};
use package_toolkit_for_rust_laravel::config::ConfigError;
use serde_json::Value;

use crate::config::TicketsConfig;
use crate::enums::{Automation, StatusCategory, TicketStatus};

/// A ticket lifecycle (the PHP `Contracts\TicketLifecycle` + `Contracts\TicketState`): a
/// lifecycle [`Definition`] of the `status` column that names the transition each automation
/// runs and the status category of each state. The defaults are the shipped ones, so a host
/// that only adds a transition implements [`Definition::define`] alone.
pub trait TicketLifecycleDefinition: Definition {
    /// The transition the automation applies, or `None` to switch it off. The transition must
    /// allow the system (`allow_system()`): automations run as the system.
    fn automation(&self, hook: Automation) -> Option<String> {
        TicketLifecycle::automation(hook).map(str::to_owned)
    }

    /// The status category of the stored state `state`: every state needs one, it is all the
    /// package logic reads of a state.
    fn category(&self, state: &str) -> Option<StatusCategory> {
        TicketLifecycle::category(state)
    }

    /// The colour of the stored state `state` in the API's `status` (the PHP state enum's
    /// `HasColor`), or `None`. The label is the lifecycle's own state label.
    fn color(&self, state: &str) -> Option<String> {
        TicketStatus::parse(state)
            .and_then(|status| status.color())
            .map(str::to_owned)
    }
}

impl TicketLifecycleDefinition for TicketLifecycle {}

/// A state of the ticket lifecycle in use (the PHP `Contracts\TicketState`): the stored value
/// and its status category, which is all the package logic reads of a state. With the shipped
/// lifecycle it is a [`TicketStatus`]; with a host lifecycle, one of the host's states.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TicketState {
    value: String,
    category: StatusCategory,
}

impl TicketState {
    /// The stored state `value` in the lifecycle in use, or `None` when it has no status category
    /// there (it is not one of its states).
    #[must_use]
    pub fn of(value: &str) -> Option<Self> {
        definition().category(value).map(|category| Self {
            value: value.to_owned(),
            category,
        })
    }

    /// The stored value.
    #[must_use]
    pub fn value(&self) -> &str {
        &self.value
    }

    /// The status category.
    #[must_use]
    pub const fn category(&self) -> StatusCategory {
        self.category
    }

    /// The shipped status, when the state is one.
    #[must_use]
    pub fn status(&self) -> Option<TicketStatus> {
        TicketStatus::parse(&self.value)
    }

    /// The lifecycle's label of the state (the key itself when it declares none).
    #[must_use]
    pub fn label(&self) -> String {
        compiled().map_or_else(|| self.value.clone(), |compiled| compiled.state_label(&self.value))
    }

    /// The colour [`TicketLifecycleDefinition::color`] gives the state.
    #[must_use]
    pub fn color(&self) -> Option<String> {
        definition().color(&self.value)
    }

    /// Whether the ticket is still being worked on.
    #[must_use]
    pub const fn is_unresolved(&self) -> bool {
        self.category.is_unresolved()
    }
}

impl std::fmt::Display for TicketState {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.value)
    }
}

impl PartialEq<TicketStatus> for TicketState {
    fn eq(&self, other: &TicketStatus) -> bool {
        self.value == other.as_str()
    }
}

/// The lifecycle in use and its compiled form.
struct Active {
    definition: Arc<dyn TicketLifecycleDefinition>,
    compiled: Option<Arc<CompiledDefinition>>,
}

static ACTIVE: LazyLock<RwLock<Active>> = LazyLock::new(|| {
    RwLock::new(Active {
        definition: Arc::new(TicketLifecycle),
        compiled: None,
    })
});

/// Makes `definition` the ticket lifecycle of this process.
pub(crate) fn install(definition: Arc<dyn TicketLifecycleDefinition>) {
    if let Ok(mut active) = ACTIVE.write() {
        *active = Active {
            definition,
            compiled: None,
        };
    }
}

/// The ticket lifecycle in use.
pub(crate) fn definition() -> Arc<dyn TicketLifecycleDefinition> {
    ACTIVE.read().map_or_else(
        |_| Arc::new(TicketLifecycle) as Arc<dyn TicketLifecycleDefinition>,
        |active| Arc::clone(&active.definition),
    )
}

fn compile(definition: &dyn TicketLifecycleDefinition) -> Result<CompiledDefinition, String> {
    let mut builder = LifecycleBuilder::default();
    definition.define(&mut builder);
    CompiledDefinition::compile(&definition.name(), &builder).map_err(|error| error.to_string())
}

/// The ticket lifecycle in use, compiled (`None`: it does not compile; the boot refuses it).
pub(crate) fn compiled() -> Option<Arc<CompiledDefinition>> {
    if let Ok(active) = ACTIVE.read()
        && let Some(compiled) = &active.compiled
    {
        return Some(Arc::clone(compiled));
    }
    let compiled = Arc::new(compile(&*definition()).ok()?);
    if let Ok(mut active) = ACTIVE.write() {
        active.compiled = Some(Arc::clone(&compiled));
    }
    Some(compiled)
}

/// Checks a ticket lifecycle as the PHP boot does: it compiles, every state has a status
/// category, and every automation names a transition that allows the system.
///
/// # Errors
///
/// A [`ConfigError`] under `tickets.lifecycle` naming the first problem.
pub fn validate_lifecycle(definition: &dyn TicketLifecycleDefinition) -> Result<(), ConfigError> {
    let invalid = |value: &str, expected: &str| ConfigError::invalid("tickets.lifecycle", value, expected);
    let compiled = compile(definition).map_err(|error| invalid(&definition.name(), &error))?;
    for state in &compiled.states {
        if definition.category(&state.key).is_none() {
            return Err(invalid(&state.key, "a state with a status category"));
        }
    }
    for hook in Automation::ALL {
        let Some(name) = definition.automation(*hook) else {
            continue;
        };
        match compiled.transition(&name) {
            Some(transition) if transition.allow_system || transition.system_only => {}
            Some(_) => return Err(invalid(&name, "an automation transition that allows the system")),
            None => return Err(invalid(&name, "an automation naming a transition of the lifecycle")),
        }
    }
    Ok(())
}

/// The transition the automation runs in the lifecycle in use.
pub(crate) fn automation(hook: Automation) -> Option<String> {
    definition().automation(hook)
}

/// The stored states in `categories`, in the lifecycle in use.
pub(crate) fn states_in(categories: &[StatusCategory]) -> Vec<String> {
    let definition = definition();
    let Some(compiled) = compiled() else {
        return Vec::new();
    };
    compiled
        .states
        .iter()
        .filter(|state| {
            definition
                .category(&state.key)
                .is_some_and(|category| categories.contains(&category))
        })
        .map(|state| state.key.clone())
        .collect()
}

/// The stored state transition `name` leads to, in the lifecycle in use.
pub(crate) fn target(name: &str) -> Option<String> {
    compiled().and_then(|compiled| compiled.transition(name).map(|transition| transition.to.clone()))
}

/// Whether `state` is a state of the lifecycle in use.
pub(crate) fn has_state(state: &str) -> bool {
    compiled().is_some_and(|compiled| compiled.has_state(state))
}

/// The lifecycle in use as a [`Definition`] (for the model's lifecycle list).
pub(crate) struct InUse;

impl Definition for InUse {
    fn name(&self) -> String {
        definition().name()
    }

    fn define(&self, lifecycle: &mut LifecycleBuilder) {
        definition().define(lifecycle);
    }
}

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

/// The status category of an optional stored state, in the lifecycle in use.
pub(crate) fn category(state: Option<&str>) -> Option<StatusCategory> {
    let definition = definition();
    state.and_then(|state| definition.category(state))
}
