use private_cloud_core::database::{UserId, migrate};
use sqlx::types::Uuid;
use sqlx::{Postgres, Transaction};

use crate::postgres::{LOGIN_ROLE, TestDatabase};

const ADA: UserId = UserId(Uuid::from_u128(0xa));
/// SQLSTATE
const INSUFFICIENT_PRIVILEGE: &str = "42501";
const BOB: UserId = UserId(Uuid::from_u128(0xb));

async fn database_with_two_users() -> TestDatabase {
    let test_database = TestDatabase::migrated().await;
    test_database
        .execute_as_admin(&format!(
            "INSERT INTO core.users (id, name, role) VALUES ('{}', 'Ada', 'admin'), ('{}', 'Bob', 'user')",
            ADA.0, BOB.0
        ))
        .await;
    test_database
}

async fn visible_names(transaction: &mut Transaction<'static, Postgres>) -> Vec<String> {
    sqlx::query_scalar("SELECT name FROM core.users ORDER BY name")
        .fetch_all(&mut **transaction)
        .await
        .unwrap()
}

#[tokio::test]
async fn migration_can_run_twice() {
    let test_database = TestDatabase::empty().await;
    let options = test_database.admin_url().parse().unwrap();
    migrate(&options).await.unwrap();
    migrate(&options).await.unwrap();
    test_database.database().check_login_role().await.unwrap();
}

#[tokio::test]
async fn transaction_sees_only_the_rows_of_its_user() {
    let database = database_with_two_users().await.database();
    for (user_id, name) in [(ADA, "Ada"), (BOB, "Bob")] {
        let mut transaction = database.begin_for_user(user_id).await.unwrap();
        assert_eq!(visible_names(&mut transaction).await, [name]);
    }
}

#[tokio::test]
async fn transaction_without_user_sees_no_rows() {
    let database = database_with_two_users().await.database();
    // Leaves a pooled connection behind that has already worked for a User.
    let transaction = database.begin_for_user(ADA).await.unwrap();
    transaction.commit().await.unwrap();

    let mut transaction = database.begin_without_user().await.unwrap();
    assert!(visible_names(&mut transaction).await.is_empty());
}

#[tokio::test]
async fn roles_of_the_core_own_no_table_and_cannot_bypass_row_level_security() {
    let database = TestDatabase::migrated().await.database();
    let mut transaction = database.begin_without_user().await.unwrap();
    let roles: Vec<(String, bool, bool, i64)> = sqlx::query_as(
        "SELECT rolname::text, rolsuper, rolbypassrls,
                (SELECT count(*) FROM pg_class WHERE relowner = pg_roles.oid)
           FROM pg_roles WHERE rolname IN ('core_user', $1) ORDER BY rolname",
    )
    .bind(LOGIN_ROLE)
    .fetch_all(&mut *transaction)
    .await
    .unwrap();
    assert_eq!(
        roles,
        [
            (LOGIN_ROLE.to_owned(), false, false, 0),
            ("core_user".to_owned(), false, false, 0),
        ]
    );
}

/// Catches a new table whose author forgot Row-Level-Security.
#[tokio::test]
async fn every_table_enables_row_level_security() {
    let database = TestDatabase::migrated().await.database();
    let mut transaction = database.begin_without_user().await.unwrap();
    let unprotected: Vec<String> = sqlx::query_scalar(
        "SELECT relname::text FROM pg_class
          WHERE relnamespace = 'core'::regnamespace AND relkind IN ('r', 'p') AND NOT relrowsecurity",
    )
    .fetch_all(&mut *transaction)
    .await
    .unwrap();
    assert!(unprotected.is_empty(), "{unprotected:?}");
}

#[tokio::test]
async fn core_can_create_only_the_user_of_the_setup_and_only_as_admin() {
    let test_database = TestDatabase::migrated().await;
    let database = test_database.database();
    for (setup_user, created_user, role, is_allowed) in [
        (None, ADA, "admin", false),
        (Some(BOB), ADA, "admin", false),
        (Some(ADA), BOB, "admin", false),
        (Some(ADA), ADA, "user", false),
        (Some(ADA), ADA, "admin", true),
    ] {
        let mut transaction = database.begin_for_user(ADA).await.unwrap();
        let mut result = Ok(());
        if let Some(setup_user) = setup_user {
            result = sqlx::query("INSERT INTO core.setup (first_user_id) VALUES ($1)")
                .bind(setup_user.0)
                .execute(&mut *transaction)
                .await
                .map(drop);
        }
        if result.is_ok() {
            result = sqlx::query("INSERT INTO core.users (id, name, role) VALUES ($1, 'Ada', $2)")
                .bind(created_user.0)
                .bind(role)
                .execute(&mut *transaction)
                .await
                .map(drop);
        }
        assert_eq!(
            result.is_ok(),
            is_allowed,
            "{setup_user:?} {created_user:?} {role}"
        );
    }
}

#[tokio::test]
async fn core_can_change_only_the_needed_columns() {
    let database = TestDatabase::migrated().await.database();
    let mut transaction = database.begin_without_user().await.unwrap();
    let changeable: Vec<String> = sqlx::query_scalar(
        "SELECT relname || '.' || attname FROM pg_attribute JOIN pg_class ON pg_class.oid = attrelid
          WHERE relnamespace = 'core'::regnamespace AND relkind = 'r' AND attnum > 0
            AND has_column_privilege('core_user', attrelid, attnum, 'UPDATE') ORDER BY relname, attnum",
    )
    .fetch_all(&mut *transaction)
    .await
    .unwrap();
    assert_eq!(
        changeable,
        [
            "backup_secrets.pending_password",
            "backup_secrets.pending_password_id",
            "backup_secrets.pending_since",
            "backup_secrets.s3_secret_access_key",
            "backup_secrets.healthchecks_url",
            "backup_settings.enabled",
            "backup_settings.run_interval",
            "backup_settings.start_time",
            "backup_settings.time_zone",
            "backup_settings.keep_days",
            "backup_settings.keep_weeks",
            "backup_settings.keep_months",
            "backup_settings.disk_enabled",
            "backup_settings.s3_enabled",
            "backup_settings.s3_endpoint",
            "backup_settings.s3_region",
            "backup_settings.s3_bucket",
            "backup_settings.s3_folder",
            "backup_settings.s3_access_key_id",
            "backup_state.run_requested_at",
            "backup_state.s3_check_requested_at",
            "backup_state.disk_requested_at",
            "backup_state.requested_disk_id",
            "backup_targets.last_run_at",
            "backup_targets.last_success_at",
            "backup_targets.error",
            "backup_targets.last_trial_at",
            "backup_targets.last_trial_success_at",
            "backup_targets.trial_error",
            "change_counters.last_change",
            "conflict_versions.revision_id",
            "conflict_versions.resolved_by_revision_id",
            "items.current_revision_id",
            "items.change_number",
            "passkeys.credential",
            "revisions.merged",
        ]
    );
}

/// Only the owner of the tables issues codes. A bug in the API therefore cannot create one: the database refuses it.
#[tokio::test]
async fn role_of_the_api_cannot_create_or_change_codes() {
    let test_database = TestDatabase::migrated().await;
    test_database.complete_setup_as_admin().await;
    let database = test_database.database();
    for statement in [
        "INSERT INTO core.setup_code (code_hash, expires_at) VALUES ('', now())",
        "UPDATE core.setup_code SET code_hash = ''",
        "INSERT INTO core.recovery_codes SELECT id, '', now() FROM core.users",
        "UPDATE core.recovery_codes SET code_hash = ''",
    ] {
        let mut transaction = database.begin_for_user(ADA).await.unwrap();
        let error = sqlx::query(statement)
            .execute(&mut *transaction)
            .await
            .unwrap_err();
        let code = error
            .into_database_error()
            .unwrap()
            .code()
            .unwrap()
            .into_owned();
        assert_eq!(code, INSUFFICIENT_PRIVILEGE, "{statement}");
    }
}

/// The command `recovery-code` names a User only by the name.
#[tokio::test]
async fn two_users_cannot_have_the_same_name() {
    let test_database = database_with_two_users().await;
    test_database
        .execute_as_admin(
            "INSERT INTO core.users (id, name, role) VALUES (gen_random_uuid(), 'Ada', 'user')
             ON CONFLICT (name) DO NOTHING",
        )
        .await;
    let users: i64 = test_database
        .fetch_as_admin("SELECT count(*) FROM core.users")
        .await;
    assert_eq!(users, 2);
}

/// They run with the rights of the owner of the tables.
#[tokio::test]
async fn privileged_functions_fix_their_search_path_and_are_closed_to_other_roles() {
    let database = TestDatabase::migrated().await.database();
    let mut transaction = database.begin_without_user().await.unwrap();
    let functions: Vec<(String, Option<Vec<String>>, bool, bool)> = sqlx::query_as(
        "SELECT proname::text, proconfig, has_function_privilege('core_user', oid, 'EXECUTE'),
                has_function_privilege($1, oid, 'EXECUTE')
           FROM pg_proc WHERE pronamespace = 'core'::regnamespace AND prosecdef ORDER BY proname",
    )
    .bind(LOGIN_ROLE)
    .fetch_all(&mut *transaction)
    .await
    .unwrap();
    let fixed_search_path = Some(vec!["search_path=pg_catalog, pg_temp".to_owned()]);
    assert_eq!(
        functions,
        [
            "confirm_backup_password",
            "delete_expired_sessions",
            "find_recovery",
            "use_session"
        ]
        .map(|name| (name.to_owned(), fixed_search_path.clone(), true, false))
    );
}
