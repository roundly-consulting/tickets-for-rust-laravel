<!-- roundly-hero:start -->
<p align="center">
  <a href="https://roundly-consulting.com/open-source/docs/tickets-for-rust-laravel?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=tickets-for-rust-laravel">
    <img src="https://raw.githubusercontent.com/roundly-consulting/tickets-for-rust-laravel/main/art/hero.png" alt="Tickets for Rust Laravel — Roundly open source" width="100%">
  </a>
</p>
<!-- roundly-hero:end -->

<!-- roundly-badges:start -->
<p align="center">
  <a href="https://crates.io/crates/tickets-for-rust-laravel"><img src="https://img.shields.io/crates/v/tickets-for-rust-laravel?style=flat-square&label=release" alt="Latest release"></a>
  <a href="https://docs.rs/tickets-for-rust-laravel"><img src="https://img.shields.io/docsrs/tickets-for-rust-laravel?style=flat-square&label=docs.rs" alt="docs.rs"></a>
  <a href="https://github.com/roundly-consulting/tickets-for-rust-laravel/actions/workflows/run-tests.yml"><img src="https://img.shields.io/github/actions/workflow/status/roundly-consulting/tickets-for-rust-laravel/run-tests.yml?branch=main&style=flat-square&label=tests" alt="Tests"></a>
  <a href="https://github.com/roundly-consulting/tickets-for-rust-laravel/actions/workflows/lint.yml"><img src="https://img.shields.io/github/actions/workflow/status/roundly-consulting/tickets-for-rust-laravel/lint.yml?branch=main&style=flat-square&label=lint" alt="Lint"></a>
  <a href="https://donate.stripe.com/dRmeVe8FX5PF1Qd9pXcEw00"><img src="https://img.shields.io/badge/donate-support%20our%20open%20source-F24E29?style=flat-square&logo=stripe&logoColor=white" alt="Donate"></a>
  <a href="https://www.patreon.com/cw/roundly"><img src="https://img.shields.io/badge/patreon-become%20a%20patron-F96854?style=flat-square&logo=patreon&logoColor=white" alt="Patreon"></a>
  <a href="https://roundly-consulting.com/support-us?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=tickets-for-rust-laravel#crypto"><img src="https://img.shields.io/badge/crypto-BTC%20%C2%B7%20ETH%20%C2%B7%20BNB%20%C2%B7%20SOL-F7931A?style=flat-square&logo=bitcoin&logoColor=white" alt="Crypto"></a>
</p>
<!-- roundly-badges:end -->

# Tickets for Rust Laravel

A help desk for any Laravel Rust app: tickets with per-project references, a status lifecycle,
assignment, due dates, custom fields, tags, watchers, links, merges, a conversation with internal
notes, attachments, guest requesters and notifications. The Rust twin of
[tickets-for-laravel](https://github.com/roundly-consulting/tickets-for-laravel): same tables,
same rules, same wire format.

## Installation

Requires Rust 1.99 and Laravel Rust 0.4.

```bash
cargo add tickets-for-rust-laravel
cargo add lifecycle-for-rust-laravel
cargo add comments-for-rust-laravel
cargo add approvals-for-rust-laravel
cargo add likes-for-rust-laravel
cargo add reports-for-rust-laravel
cargo add attributes-for-rust-laravel
cargo add media-library-for-rust-laravel
cargo add query-builder-for-rust-laravel
```

Host models keyed by UUID or ULID take the `uuid-keys` / `ulid-keys` feature (`TICKETS_KEY_TYPE`);
tickets keyed by UUID or ULID take `uuid-ids` / `ulid-ids` (`TICKETS_PRIMARY_KEY_TYPE`):

```toml
tickets-for-rust-laravel = { version = "0.2", features = ["uuid-keys", "uuid-ids"] }
```

Your app adds those crates' providers too (comments brings approvals, likes and reports along).
The crate's `sqlite`, `postgres` and `mysql` features are for its standalone builds, tests and
docs.rs only: your app's own `laravel-rust` driver feature (`database-postgres`, `database-mysql`
or `database-sqlite`) completes the build.

## Usage

Register the provider with your models in their roles (and the ticket with lifecycle and the media
library), then file and work tickets through the helper:

```rust
use tickets_for_rust_laravel::{Ticket, TicketsServiceProvider, tickets};

providers.add(MediaLibraryServiceProvider::default().model::<Ticket>().model::<Comment>());
providers.add(LifecycleServiceProvider::new().subject::<Ticket>());
providers.add(TicketsServiceProvider::new().requester::<User>("user").assignable::<User>("user"));

let ticket = tickets()
    .make()
    .subject("Printer on floor 3 is jammed")
    .requester(ModelRef::of(&ada))
    .create()
    .await?;                                   // TCK-1, status "new"

let mut handle = tickets().for_ticket(&ticket).by(Some(ModelRef::of(&grace)));
handle.assign(ModelRef::of(&grace)).await?;    // opens it
handle.reply(ReplyData::new("A technician is on the way."), None).await?;
handle.resolve(Some("Paper removed.".into())).await?;
```

Tests bind the fake, which runs every call and records it:

```rust
let fake = Arc::new(TicketsFake::new());
app.swap_as(fake.clone() as Arc<dyn TicketsApi>);
// … run the code under test …
fake.assert_assigned(Some("TCK-1"), None);
```

<!-- roundly-docs:start -->
## Documentation

The full documentation (configuration, every feature and its API, and testing) lives on our
website: **[roundly-consulting.com/open-source/docs/tickets-for-rust-laravel](https://roundly-consulting.com/open-source/docs/tickets-for-rust-laravel?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=tickets-for-rust-laravel)**

Release notes are in [CHANGELOG.md](CHANGELOG.md). To contribute, see the
[contributing guide](https://github.com/roundly-consulting/.github/blob/main/CONTRIBUTING.md).
<!-- roundly-docs:end -->

<!-- roundly-support:start -->
## Support our work

This crate is free and open source, built and maintained by
[Roundly Consulting](https://roundly-consulting.com/open-source?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=tickets-for-rust-laravel).
If it saves you time, please consider supporting our open-source work — a one-time donation, a
monthly pledge on Patreon or a crypto donation helps fund maintenance, new features and new
packages.

<a href="https://donate.stripe.com/dRmeVe8FX5PF1Qd9pXcEw00"><img src="https://img.shields.io/badge/Donate-Support%20Roundly%20open%20source-F24E29?style=for-the-badge&logo=stripe&logoColor=white" alt="Donate to Roundly open source"></a>
<a href="https://www.patreon.com/cw/roundly"><img src="https://img.shields.io/badge/Patreon-Become%20a%20patron-F96854?style=for-the-badge&logo=patreon&logoColor=white" alt="Become a patron on Patreon"></a>
<a href="https://roundly-consulting.com/support-us?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=tickets-for-rust-laravel#crypto"><img src="https://img.shields.io/badge/Crypto-BTC%20%C2%B7%20ETH%20%C2%B7%20BNB%20%C2%B7%20SOL-F7931A?style=for-the-badge&logo=bitcoin&logoColor=white" alt="Donate crypto: BTC, ETH, BNB or SOL"></a>
<!-- roundly-support:end -->

## License

The MIT License (MIT). See [LICENSE.md](LICENSE.md).
