# Changelog

All notable changes to `tickets-for-rust-laravel` are documented in this file. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## 0.2.0 - 2026-12-17

### Changed

- Builds on Laravel Rust 0.4 (`laravel-rust = "0.4"`) and the 0.2 roundly crates (lifecycle,
  comments, attributes, media-library, query-builder, sluggable, translatable, enums, toolkit).
- **Breaking:** `HostKey` (the `ulid-keys` feature) and `TicketId` (the `ulid-ids` feature) are
  `laravel::str::Ulid` instead of the toolkit's removed `LowerUlid`. Keys still bind, store and
  print lower case, read all upper or all lower case, and a mixed-case spelling is still refused.
- **Breaking:** a guard passed to `TicketsServiceProvider::api_via` implements Laravel Rust 0.4's
  `RequestGuard`, whose `user` takes `&mut Request`.

## 0.1.0 - 2026-12-16

### Changed

- Builds on Laravel Rust 0.3 (`laravel-rust = "0.3"`); migrations take 0.3's `Transaction`. With the lower crates on
  0.3, `Ticket`, `TicketGuest`, `TicketCategory` and `TicketTag` implement the toolkit's `SoftDeletable` (the
  ticket's column moved there from `impl LifecycleSubject`), so attributes skips a trashed ticket's or guest's legacy
  unique value and sluggable's `find_by_slug` hides trashed categories and tags, as PHP's `SoftDeletes` scope does.
- ULID keys (`ulid-keys` / `ulid-ids`, owner Q28): `HostKey` and `TicketId` are the toolkit's `LowerUlid`, so
  ticket and guest keys and every host morph column are bound and stored lower case, as PHP's `HasUlids` writes
  them. Keys print lower case and still read either case (mixed case is refused). Rows an earlier build stored upper
  case need a one-time `lower(...)` update.
- Trashed host rows read as gone where PHP loads them through `morphTo` or `query()` (owner Q25): `TicketParty` and
  `TicketProject` require the toolkit's `SoftDeletable` (re-exported as `tickets_for_rust_laravel::SoftDeletable`), so
  every host type adds `impl SoftDeletable for User {}`, or `const DELETED_AT: Option<&'static str> =
  Some("deleted_at")` for a soft-deleted model. A trashed user, team or project then has no display name, renders as
  `null`, gets no notifications, is refused as an API reference and matches nothing in the index filters, and a
  category's trashed default assignee gives way to the nearest ancestor's. A registered requester or assignee whose
  row is gone is no longer notified either. A model the host hands in (assigning through the manager, a project's
  prefix, the signed-in user's agent check) still counts when trashed, as in PHP.

### Added

- Tickets with per-project references (`TCK-42`, `SUP-7`), unique under concurrency, on the
  lifecycle crate's status workflow (start, wait, hold, resume, resolve, reopen, close, dismiss).
- Requesters (host models or guests), assignment with strategies, watchers, tags, links with
  cycle checks, merge, categories with defaults, custom fields with rules and draft states
  (`TICKETS_FIELDS_DEFER_REQUIRED_IN`, `defer_required_fields()`, `fields().assert_required()`).
- The conversation (replies, internal notes, mentions, edits) on the comments crate, and
  attachments on the media library.
- SLA due dates, the due-soon and overdue sweep, auto-close, and the activity log.
- Events for every change, queued notifications through a `TicketNotifier`, the console commands
  and the schedule.
- The `tickets()` manager, handles, builders and the `TicketsFake`; host traits for requesters,
  assignees and projects.
- JSON resources without class names, the index filters and sorts, and the opt-in JSON API with
  guest links (`TicketsServiceProvider::api::<User>()`, `TICKETS_ROUTES=on`).
- `TicketPolicy`: the API's permission rules as a trait whose methods default to the shipped
  `DefaultTicketPolicy`; bind one to replace single rules (the PHP policy class swap), and ask the
  same rules from host code with `tickets().policy()`.
- `ActorFromAuth::<User>` route middleware: the request's signed-in user acts in every tickets
  call without `by(..)` (the PHP `tickets.actor.from_auth` and `actor.guard`).
- UUID and ULID keys (`tickets.key_type`, `tickets.primary_key_type`): the `uuid-keys` /
  `ulid-keys` features type every host morph column and forward to lifecycle's actor keys; the
  `uuid-ids` / `ulid-ids` features type `tickets.id`, `ticket_guests.id` and every column pointing
  at a ticket, and forward to lifecycle's subject keys, attributes and comments. The host traits
  and the API user take `Model<Key = HostKey>`. The boot stops when `TICKETS_KEY_TYPE` /
  `TICKETS_PRIMARY_KEY_TYPE` names another type, or when the two types differ while the comments
  provider or guests are in use.
- The keyset walks of `tickets:sweep` and `tickets:prune-fields` stop with an error instead of
  repeating a page when the ticket keys don't move past the cursor (upper-case ULIDs an earlier
  build stored).

### Fixed

- An at-dispatch listener that runs another ticket action no longer overflows a 2 MiB stack in a debug build
  (PostgreSQL, Laravel Rust 0.3): the operation dispatcher returns each action's future boxed instead of being one
  `async fn` whose poll frame held a slot for every action (stack need 2.1 MB → 1.2 MB).

- An API `integer` field (`category_id`, `parent_id`, `position`, …) reads as PHP's
  `FILTER_VALIDATE_INT`: `"05"` is refused, surrounding blanks are fine. A signed guest link
  names its guest by the canonical key only.
- A query key nested past 64 levels is dropped (query-builder's bounded parser) instead of
  overflowing the worker's stack and aborting the process.
- A list that fails its `max` skips its item rules, and `distinct` runs in one pass.
- In query-builder's `ignore` mode an unknown filter no longer lists every ticket: the list stays
  scoped to the viewer and hides trashed tickets.
- A restricted agent's default sort and deleting a tag join a subquery instead of binding every
  ticket id, which a large scope pushed past the driver's bind limit.
- Durations: a part too large for a calendar span (`P20000Y`) is refused instead of panicking, a
  category `default_due_in` or `TICKETS_GUEST_LINK_TTL` whose date the calendar can't hold is
  refused, and `Duration::after` answers `None` past the calendar instead of "now".
  `TICKETS_ATTACHMENTS_MAX_KB` is capped so the byte limit can't overflow.
- Durations add as Carbon does in the application's zone (`APP_TIMEZONE`, default UTC): Jan 31 +
  `P1M` is Mar 3, and a calendar day across a DST change is 23 or 25 hours.
- `TICKETS_ROUTES_PREFIX` and `TICKETS_GUESTS=off` are honoured: the routes read the
  application's settings when they mount, not the defaults.
- The guest routes are stateless in session mode too, so a guest front end on another origin
  is no longer refused with 419.
- Guest attachment URLs expire with the guest's link instead of a fresh link TTL.
- The API throttle runs after authentication and counts each user (with `api_via` every client
  behind one IP shared it); the guest throttle counts per IP and ticket.
- Guests can be added and removed as watchers through the API when no watchable list is set
  (the default list now holds `guest`, as in PHP).
- Error statuses match PHP: a locked conversation answers `409 ticket_closed` and an
  unauthorized comment action `403 forbidden`. Lifecycle, comments, attributes and media errors
  PHP does not map keep their own status and message (a storage failure is a reported 500, no
  longer a 422 with the disk's details); `TicketsError::Attributes` and `::Media` are gone.
- A failing after-commit listener no longer turns a committed write into an error (a retry
  filed a second ticket): the failure is reported and the result returned.
- Events of a ticket action that an at-dispatch listener runs are dispatched too, and a nested
  level's events go with its parent, so a parent that fails drops them.
- Soft-deleted guests, categories and tickets are no longer read as live: a trashed guest's
  link stops working, a trashed category, guest or deleted host row renders as `null`, links
  to a trashed ticket are not listed, and a mention on a trashed ticket announces nothing.
- Statuses no longer tell a requester which tickets exist: endpoints that take a body check the
  viewer may see the ticket before validating it, and link and merge authorize the caller's own
  ticket before looking up the one named.
- Concurrent first tickets in a new sequence scope no longer deadlock on MySQL: a missing
  sequence row is upserted instead of read with a gap lock, and the test suite gains a MySQL leg.
- Rules the package can't enforce fail closed: a field definition with an unknown rule, a bad
  bound or a pattern Rust's regex can't compile is refused, a stored one refuses every value,
  and `TICKETS_FIELDS_ALLOWED_RULES` or guest field rules naming one fail at boot.
- The plain-text mail no longer shows Markdown escapes ("Printer \(3rd floor\)"); the lines keep
  them for a Markdown notifier, and `mail_text::unescape` is their inverse.
- `Debug` for `TicketNotification` and `Outcome::Url` leaves out the mail address and the signed
  guest link.
- Field errors keep the rule order, as Laravel's, so `message` names the first failing field.
- A map key holding a dot (`options: {"1.5": …}`) is checked as one key, not a path.
- `messages_count` is counted in the database (as PHP's `withCount`); listing tickets no longer
  loads every comment body.
- A tag looked up by name compares the slug cut as the stored one (80 characters), so a long
  transliterated name finds its tag instead of making `-2`, `-3` copies.
- The tag lookup under `lock:tags` is a locking read, so on MySQL a tag another request just
  committed is found instead of created twice.
- An explicit watch always makes the watcher's row explicit, also when the row was added by
  another request after its read (insert or ignore, then the downgrade, as PHP).
- Migration `0001_01_01_000011_store_ticket_instants_as_datetime` mirrors the PHP twin's `0011`
  (MySQL instants as `DATETIME`); this crate already creates `datetime` columns, so it is a no-op.
- A host swaps the ticket lifecycle with `TicketsServiceProvider::lifecycle` and the
  `TicketLifecycleDefinition` trait (the PHP `tickets.lifecycle`): automations, status
  categories, scopes and the due-date sweep follow it, and the boot checks it
  (`validate_lifecycle`). Every status read follows it too: `Ticket::state()` and
  `TicketHandle::status()` return a `TicketState` (value, category, label, colour), and
  `status_category()` / `is_*()` read the host's categories, so the policy, merge, reply
  automations, guest links, revoke-on-close and the overdue send-time check honour host states.
- `TicketsConfig::disk()`: a blank `TICKETS_ATTACHMENTS_DISK` is `local`, as in PHP.
- The crate re-exports `ModelRef`, `RefKey`, `async_trait` and `Helpers` (and `TicketSequence`, the one model it missed), so hosts don't add the
  toolkit or the enums crate for them.
- Outside a running application the API answers `NoApplication` instead of panicking.
- Host keys are read canonically: `parties::int_key`, route keys and the fake's filters refuse
  `"05"`, `"+5"` and `" 5"`, so one row never answers to many spellings.
- `TicketFactory` gains the PHP factory's states: `requested_by`, `assigned_to`, `in_project`
  and `in_status`.
- `tickets:doctor` checks for real: `api/policy` errors when the API is served without a
  `TicketsGate`, `attachments/disk` warns about the web-served `public` disk, and
  `attachments/temporary_urls` probes the disks when media-library's stream route is off.
- Removed the unused `TICKETS_REGISTER_POLICY` and `TICKETS_ACTOR_GUARD` settings; `Flag`
  defaults are typed (`Flag(true)`), so `Flag` no longer converts from text with a panic; rustdoc
  of the guest link, `TicketHandle::update` and `acting_as` corrected.
- `TicketProject::ticket_categories()`, `ticket_fields()` and `ticket_tags()` hide deleted rows,
  as PHP's relations do.
- A date-only `created_to` / `due_to` filter (and a whole-day date-time field filter) runs to the
  last instant of the day, so a row stored later in its last second matches; a new ticket's
  `due_at` keeps whole seconds, as `set_due_date` does.
- A ticket subject with line breaks no longer stops its notification mails: the mail subject
  puts each run of control characters on one line as a space.
- An upload that doesn't parse (one file under `attachments` without `[]`, text under `file`)
  is a 422 on its field, as in PHP, instead of a 201 that dropped the file.
