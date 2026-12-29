//! Making the server's role and database before a start or a restore (decision 0040).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    missing_docs,
    reason = "integration tests"
)]

mod common;

use scribant_store::Store;
use scribant_store::backup::{prepare_database, server_login};
use sqlx::Connection as _;

#[tokio::test]
async fn the_role_and_database_are_made_once_and_kept_in_step() {
    let (_, some_admin) = common::bare_database().await;
    let base = some_admin.rsplit_once('/').unwrap().0.to_owned();
    let id = std::process::id();
    let (role, database) = (format!("server_{id}"), format!("scribant_{id}"));
    let admin = format!("{base}/{database}");
    let server_url = |password: &str| {
        base.replacen("postgres:postgres@", &format!("{role}:{password}@"), 1) + "/" + &database
    };

    assert_eq!(
        server_login(&server_url("first-pass")).unwrap(),
        (role.clone(), "first-pass".to_owned(), database.clone())
    );
    prepare_database(&admin, &role, "first-pass", &database)
        .await
        .unwrap();
    // Again, with a new password: nothing breaks, and only the new password works.
    prepare_database(&admin, &role, "second-pass", &database)
        .await
        .unwrap();
    assert!(
        sqlx::PgConnection::connect(&server_url("first-pass"))
            .await
            .is_err()
    );
    let mut conn = sqlx::PgConnection::connect(&server_url("second-pass"))
        .await
        .unwrap();
    let owner: String = sqlx::query_scalar(
        "SELECT pg_get_userbyid(datdba) FROM pg_database WHERE datname = current_database()",
    )
    .fetch_one(&mut conn)
    .await
    .unwrap();
    assert_eq!(owner, role);
    // Empty, so a restore can go into it; with the audit schema, a server can start on it.
    let tables: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pg_tables WHERE schemaname NOT IN ('pg_catalog', 'information_schema')",
    )
    .fetch_one(&mut conn)
    .await
    .unwrap();
    assert_eq!(tables, 0);
    scribant_store::install_audit(&admin, &role).await.unwrap();
    Store::connect(&server_url("second-pass")).await.unwrap();

    // A superuser is never made the server's role.
    assert!(
        prepare_database(&admin, "postgres", "x", &database)
            .await
            .is_err()
    );
}
