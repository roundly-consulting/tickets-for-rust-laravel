//! The host fixtures of the PHP twin's test case: users (agents flagged, soft-deleted), teams with
//! members, projects with a reference prefix.

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("users", |table| {
            table.id();
            table.string("name").nullable();
            table.string("email").nullable();
            table.boolean("is_agent").default(false);
            table.string("password").default("");
            table.string("remember_token").nullable();
            table.timestamps();
            table.soft_deletes();
        })
        .await?;
    tx.schema()
        .create("teams", |table| {
            table.id();
            table.string("name");
            table.timestamps();
        })
        .await?;
    tx.schema()
        .create("team_user", |table| {
            table.big_integer("team_id");
            table.big_integer("user_id");
        })
        .await?;
    tx.schema()
        .create("projects", |table| {
            table.id();
            table.string("name");
            table.string("key").length(16);
            table.timestamps();
        })
        .await
}
