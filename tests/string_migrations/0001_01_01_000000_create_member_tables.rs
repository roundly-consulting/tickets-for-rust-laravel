//! Host tables keyed by this build's host key type (`TICKETS_KEY_TYPE`): members (requesters,
//! assignees, agents) and projects.

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("members", |table| {
            #[cfg(not(any(feature = "uuid-keys", feature = "ulid-keys")))]
            table.id();
            #[cfg(feature = "uuid-keys")]
            table.uuid("id").primary();
            #[cfg(feature = "ulid-keys")]
            table.ulid("id").primary();
            table.string("name");
            table.string("email").nullable();
            table.boolean("is_agent").default(false);
            table.string("password").default("");
            table.string("remember_token").nullable();
            table.timestamps();
        })
        .await?;
    tx.schema()
        .create("projects", |table| {
            #[cfg(not(any(feature = "uuid-keys", feature = "ulid-keys")))]
            table.id();
            #[cfg(feature = "uuid-keys")]
            table.uuid("id").primary();
            #[cfg(feature = "ulid-keys")]
            table.ulid("id").primary();
            table.string("name");
            table.string("key").length(16);
            table.timestamps();
        })
        .await
}
