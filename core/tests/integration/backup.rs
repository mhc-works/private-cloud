//! The operations of the Backup. `backup_service.rs` tests the service behind them.

use axum::http::StatusCode;
use serde_json::{Value, json};
use sqlx::ConnectOptions;
use sqlx::postgres::PgConnectOptions;

use crate::http::{error, send_json_with_token, send_with_token};
use crate::postgres::TestDatabase;
use crate::sign_in::{SignedInAda, token};

pub const PASSWORD_LENGTH: usize = 43;

/// The defaults of the spec, with changes.
pub fn settings(changes: Value) -> Value {
    let mut settings = json!({
        "enabled": false, "interval": "daily", "start_time": "01:00", "time_zone": "UTC", "keep_days": 7,
        "keep_weeks": 4, "keep_months": 6, "disk_enabled": false, "s3_enabled": false,
    });
    for (name, value) in changes.as_object().unwrap() {
        settings[name] = value.clone();
    }
    settings
}

const DISK_ID: &str = "01234567-89ab-cdef-0123-456789abcdef";

const HEALTHCHECKS_URL: &str = "https://hc.example.com/ping/only-for-tests";

pub const SECRET_ACCESS_KEY: &str = "only-for-tests-of-the-backup";

pub fn provider(changes: Value) -> Value {
    let mut provider = json!({
        "endpoint": "https://s3.example.com", "region": "eu-central-1", "bucket": "backup", "folder": "private-cloud",
        "access_key_id": "backup-key",
    });
    for (name, value) in changes.as_object().unwrap() {
        provider[name] = value.clone();
    }
    provider
}

/// What the Admin does in the App.
impl SignedInAda {
    pub async fn backup(&self) -> Value {
        let (status, body) = send_with_token(&self.core, "GET", "/backup", &self.token).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body
    }

    async fn confirmation(&self) -> Value {
        let (status, begun) =
            send_with_token(&self.core, "POST", "/confirmation/begin", &self.token).await;
        assert_eq!(status, StatusCode::OK, "{begun}");
        let options = begun["options"].as_str().unwrap();
        json!({"ceremony": begun["ceremony"], "answer": self.authenticator.sign_in(options)})
    }

    pub async fn change(&self, method: &str, path: &str, body: Value) -> (StatusCode, Value) {
        send_json_with_token(&self.core, method, path, &self.token, &body).await
    }

    pub async fn change_settings(&self, changes: Value) -> (StatusCode, Value) {
        let body = json!({"settings": settings(changes)});
        self.change("PUT", "/backup/settings", body).await
    }

    async fn create_password(&self) -> (String, Value) {
        let (status, created) = self.change("POST", "/backup/password", json!({})).await;
        assert_eq!(status, StatusCode::OK, "{created}");
        let password = created["password"].as_str().unwrap().to_owned();
        assert_eq!(password.len(), PASSWORD_LENGTH);
        (password, created["id"].clone())
    }

    async fn confirm_password(&self, id: &Value) -> (StatusCode, Value) {
        self.change(
            "POST",
            "/backup/password/confirm",
            json!({"password_id": id}),
        )
        .await
    }

    /// Returns the password that the Admin stores.
    pub async fn set_backup_password(&self) -> String {
        let (password, id) = self.create_password().await;
        assert_eq!(self.confirm_password(&id).await, done());
        password
    }

    pub async fn set_provider(
        &self,
        provider: &Value,
        secret_access_key: &str,
    ) -> (StatusCode, Value) {
        let body = json!({"provider": provider, "secret_access_key": secret_access_key});
        self.change("PUT", "/backup/provider", body).await
    }

    pub async fn request_provider_check(&self) -> (StatusCode, Value) {
        send_with_token(&self.core, "POST", "/backup/provider/check", &self.token).await
    }

    pub async fn set_healthchecks(&self, url: Value) -> (StatusCode, Value) {
        self.change("PUT", "/backup/healthchecks", json!({"url": url}))
            .await
    }

    async fn run(&self) -> (StatusCode, Value) {
        send_with_token(&self.core, "POST", "/backup/run", &self.token).await
    }
}

pub fn done() -> (StatusCode, Value) {
    (StatusCode::NO_CONTENT, Value::Null)
}

fn not_ready() -> (StatusCode, Value) {
    error(409, "backup_not_ready")
}

async fn report_disk(test_database: &TestDatabase) {
    test_database
        .execute_as_admin("UPDATE core.backup_state SET disk_configured = true")
        .await;
}

#[tokio::test]
async fn backup_is_off_with_the_defaults() {
    let ada = SignedInAda::new(Value::Null).await;
    let never = json!({
        "last_run_at": null, "last_success_at": null, "error": null, "last_trial_at": null,
        "last_trial_success_at": null, "trial_error": null,
    });
    assert_eq!(
        ada.backup().await,
        json!({
            "settings": settings(json!({})), "password": "missing", "disk_configured": false,
            "disk_choice": {"disks": [], "chosen": null, "is_pending": false, "error": null}, "is_running": false,
            "healthchecks_set": false, "disk": never, "provider": null, "provider_check": null, "s3": never,
        })
    );
}

#[tokio::test]
async fn backup_is_only_for_the_admin() {
    let ada = SignedInAda::new(Value::Null).await;
    ada.test_database
        .execute_as_admin(
            "INSERT INTO core.users (id, name, role) VALUES ('00000000-0000-0000-0000-00000000000b', 'Bob', 'user');
             INSERT INTO core.sessions (user_id, token_hash)
               VALUES ('00000000-0000-0000-0000-00000000000b', sha256('bob'));",
        )
        .await;
    let confirmation = json!({"ceremony": "unknown", "answer": "{}"});
    for (method, path, body) in [
        ("GET", "/backup", json!({})),
        (
            "PUT",
            "/backup/settings",
            json!({"settings": settings(json!({}))}),
        ),
        ("POST", "/backup/password", json!({})),
        (
            "POST",
            "/backup/password/confirm",
            json!({"password_id": "00000000-0000-0000-0000-000000000000"}),
        ),
        (
            "PUT",
            "/backup/provider",
            json!({"provider": provider(json!({})), "secret_access_key": "x"}),
        ),
        ("POST", "/backup/provider/check", json!({})),
        ("PUT", "/backup/disk", json!({"id": DISK_ID})),
        ("POST", "/backup/disks/reload", json!({})),
        ("POST", "/backup/run", json!({})),
        (
            "PUT",
            "/backup/healthchecks",
            json!({"url": HEALTHCHECKS_URL}),
        ),
    ] {
        let mut confirmed = body.clone();
        confirmed["confirmation"] = confirmation.clone();
        for body in [body, confirmed] {
            let answer = send_json_with_token(&ada.core, method, path, "bob", &body).await;
            assert_eq!(answer, error(403, "admin_only"), "{method} {path} {body}");
        }
    }
    // The database refuses it too, whatever the Core asks.
    let visible: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM core.backup_settings) + (SELECT count(*) FROM core.backup_state)
              + (SELECT count(*) FROM core.backup_targets)",
    )
    .fetch_one(&mut *begin_as(&ada.test_database, "00000000-0000-0000-0000-00000000000b").await)
    .await
    .unwrap();
    assert_eq!(visible, 0);
}

async fn begin_as(
    test_database: &TestDatabase,
    user_id: &str,
) -> sqlx::Transaction<'static, sqlx::Postgres> {
    let user_id = private_cloud_core::database::UserId(user_id.parse().unwrap());
    test_database
        .database()
        .begin_for_user(user_id)
        .await
        .unwrap()
}

#[tokio::test]
async fn confirmation_must_be_fresh_and_of_the_same_session() {
    let ada = SignedInAda::new(Value::Null).await;
    let body = |confirmation: &Value| json!({"settings": settings(json!({"keep_days": 9})), "confirmation": confirmation});
    let change = async |token: &str, body: &Value| {
        send_json_with_token(&ada.core, "PUT", "/backup/settings", token, body).await
    };

    let unknown = json!({"ceremony": "unknown", "answer": "{}"});
    for (method, path, mut body) in [
        ("PUT", "/backup/settings", body(&unknown)),
        ("POST", "/backup/password", json!({})),
        (
            "POST",
            "/backup/password/confirm",
            json!({"password_id": "00000000-0000-0000-0000-000000000000"}),
        ),
        (
            "PUT",
            "/backup/provider",
            json!({"provider": provider(json!({})), "secret_access_key": "x"}),
        ),
        ("PUT", "/backup/healthchecks", json!({"url": null})),
    ] {
        body["confirmation"] = unknown.clone();
        assert_eq!(
            ada.change(method, path, body).await,
            error(400, "unknown_ceremony"),
            "{method} {path}"
        );
    }
    let other_session = token(&ada.sign_in(Value::Null).await.1);
    let confirmation = ada.confirmation().await;
    assert_eq!(
        change(&other_session, &body(&confirmation)).await,
        error(400, "unknown_ceremony")
    );
    let wrong_answer = json!({"ceremony": ada.confirmation().await["ceremony"], "answer": "{}"});
    assert_eq!(
        change(&ada.token, &body(&wrong_answer)).await,
        error(403, "confirmation_rejected")
    );
    assert_eq!(ada.backup().await["settings"]["keep_days"], 7);

    let confirmation = ada.confirmation().await;
    assert_eq!(change(&ada.token, &body(&confirmation)).await, done());
    assert_eq!(
        change(&ada.token, &body(&confirmation)).await,
        error(400, "unknown_ceremony")
    );
    assert_eq!(ada.backup().await["settings"]["keep_days"], 9);
}

#[tokio::test]
async fn passkey_of_another_user_confirms_nothing() {
    let ada = SignedInAda::new(Value::Null).await;
    ada.test_database
        .execute_as_admin(
            "INSERT INTO core.users (id, name, role) VALUES ('00000000-0000-0000-0000-00000000000b', 'Bob', 'admin');
             INSERT INTO core.sessions (user_id, token_hash)
               VALUES ('00000000-0000-0000-0000-00000000000b', sha256('bob'));",
        )
        .await;
    let (_, begun) = send_with_token(&ada.core, "POST", "/confirmation/begin", "bob").await;
    let options = begun["options"].as_str().unwrap();
    let body = json!({
        "confirmation": {"ceremony": begun["ceremony"], "answer": ada.authenticator.sign_in(options)},
        "settings": settings(json!({})),
    });
    assert_eq!(
        send_json_with_token(&ada.core, "PUT", "/backup/settings", "bob", &body).await,
        error(403, "confirmation_rejected")
    );
}

#[tokio::test]
async fn settings_have_limits() {
    let ada = SignedInAda::new(Value::Null).await;
    for invalid in [
        json!({"interval": "hourly"}),
        json!({"start_time": "24:00"}),
        json!({"start_time": "1:00"}),
        json!({"time_zone": "Europe/Atlantis"}),
        json!({"keep_days": 0}),
        json!({"keep_weeks": -1}),
        json!({"keep_months": 121}),
    ] {
        assert_eq!(
            ada.change_settings(invalid.clone()).await,
            error(400, "invalid_input"),
            "{invalid}"
        );
    }
    let changes = json!({
        "interval": "every_6_hours", "start_time": "23:30", "time_zone": "Europe/Berlin", "keep_days": 1,
        "keep_weeks": 0, "keep_months": 0,
    });
    assert_eq!(ada.change_settings(changes.clone()).await, done());
    assert_eq!(ada.backup().await["settings"], settings(changes));
}

#[tokio::test]
async fn backup_starts_only_with_a_confirmed_password_and_a_target() {
    let ada = SignedInAda::new(Value::Null).await;
    let on = json!({"enabled": true, "disk_enabled": true});
    assert_eq!(
        ada.change_settings(json!({"disk_enabled": true})).await,
        not_ready(),
        "no folder on the Pi"
    );
    report_disk(&ada.test_database).await;
    let (_, first_id) = ada.create_password().await;
    assert_eq!(
        ada.change_settings(on.clone()).await,
        not_ready(),
        "the password is not confirmed"
    );
    assert_eq!(ada.run().await, not_ready());

    let (second_password, second_id) = ada.create_password().await;
    assert_eq!(
        ada.confirm_password(&first_id).await,
        not_ready(),
        "replaced"
    );
    assert_eq!(ada.backup().await["password"], "missing");
    assert_eq!(ada.confirm_password(&second_id).await, done());
    let backup = ada.backup().await;
    assert_eq!(backup["password"], "confirmed");
    assert!(!backup.to_string().contains(&second_password));

    assert_eq!(
        ada.change_settings(json!({"enabled": true})).await,
        not_ready(),
        "no target"
    );
    assert_eq!(ada.change_settings(on).await, done());
    assert_eq!(ada.run().await, done());
    assert_eq!(ada.backup().await["is_running"], true);
}

/// What the service reports after a request about the disk.
async fn answer_disk_request(test_database: &TestDatabase, changes: &str) {
    test_database
        .execute_as_admin(&format!(
            "UPDATE core.backup_state SET disk_answered_request = disk_requested_at, {changes}"
        ))
        .await;
}

#[tokio::test]
async fn admin_chooses_only_a_disk_of_the_list() {
    let ada = SignedInAda::new(Value::Null).await;
    let choose = async |id: &str| ada.change("PUT", "/backup/disk", json!({"id": id})).await;
    let reload =
        async || send_with_token(&ada.core, "POST", "/backup/disks/reload", &ada.token).await;
    let requested_disk = async || -> Option<String> {
        ada.test_database
            .fetch_as_admin("SELECT requested_disk_id FROM core.backup_state")
            .await
    };
    assert_eq!(choose(DISK_ID).await, error(400, "invalid_input"));

    assert_eq!(reload().await, done());
    assert_eq!(ada.backup().await["disk_choice"]["is_pending"], true);
    let disks = json!([
        {"id": DISK_ID, "name": "Backup", "bytes": 4_000_000_000_000_i64, "file_system": "ext4", "problem": null},
        {"id": "1234-ABCD", "name": "Stick", "bytes": 8_000_000_000_i64, "file_system": "exfat", "problem": "not_ext4"},
    ]);
    answer_disk_request(&ada.test_database, &format!("disks = '{disks}'")).await;
    let listed = json!({"disks": disks, "chosen": null, "is_pending": false, "error": null});
    assert_eq!(ada.backup().await["disk_choice"], listed);

    for refused in [
        "1234-ABCD",
        "",
        "/dev/sda",
        "11234567-89ab-cdef-0123-456789abcdef",
    ] {
        assert_eq!(choose(refused).await, error(400, "invalid_input"));
    }
    assert_eq!(ada.backup().await["disk_choice"], listed);

    assert_eq!(choose(DISK_ID).await, done());
    // The answer to the choice brings a new list too, so this must not replace it.
    assert_eq!(reload().await, done());
    assert_eq!(requested_disk().await.as_deref(), Some(DISK_ID));
    answer_disk_request(&ada.test_database, "disk_request_error = 'not_usable'").await;
    assert_eq!(ada.backup().await["disk_choice"]["error"], "not_usable");

    assert_eq!(choose(DISK_ID).await, done());
    let pending = &ada.backup().await["disk_choice"];
    assert_eq!(
        (&pending["is_pending"], &pending["error"]),
        (&json!(true), &Value::Null)
    );
    let chosen = format!(
        "disk_request_error = NULL, chosen_disk_id = '{DISK_ID}', chosen_disk_name = 'Backup', chosen_disk_free_bytes = 5"
    );
    answer_disk_request(&ada.test_database, &chosen).await;
    let connected = json!({"id": DISK_ID, "name": "Backup", "is_connected": true, "free_bytes": 5});
    assert_eq!(ada.backup().await["disk_choice"]["chosen"], connected);
    answer_disk_request(&ada.test_database, "disks = '[]'").await;
    let missing = json!({"id": DISK_ID, "name": "Backup", "is_connected": false, "free_bytes": 5});
    assert_eq!(ada.backup().await["disk_choice"]["chosen"], missing);
}

/// Only the service says which disks there are.
#[tokio::test]
async fn database_refuses_that_the_core_writes_the_list_of_disks() {
    let ada = SignedInAda::new(Value::Null).await;
    let admin_id: String = ada
        .test_database
        .fetch_as_admin("SELECT id::text FROM core.users")
        .await;
    for change in [
        "disks = '[]'",
        "chosen_disk_id = 'x'",
        "disk_answered_request = now()",
        "disk_configured = true",
    ] {
        let mut transaction = begin_as(&ada.test_database, &admin_id).await;
        let refusal = sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE core.backup_state SET {change}"
        )))
        .execute(&mut *transaction)
        .await;
        let code = refusal.unwrap_err().into_database_error().unwrap();
        assert_eq!(code.code().unwrap(), "42501", "{change}"); // insufficient_privilege
    }
}

#[tokio::test]
async fn provider_has_limits() {
    let ada = SignedInAda::new(Value::Null).await;
    assert_eq!(
        ada.request_provider_check().await,
        not_ready(),
        "no provider"
    );
    for (field, invalid) in [
        ("endpoint", "http://s3.example.com"),
        ("endpoint", "https://s3.example.com/path"),
        ("endpoint", "https://user@s3.example.com"),
        ("endpoint", "https://s3.example.com\nurl = x"),
        ("region", ""),
        ("bucket", "a/b"),
        ("folder", ""),
        ("folder", "../other"),
        ("folder", "/private-cloud"),
        ("folder", "a b"),
        ("access_key_id", "a:b"),
    ] {
        let provider = provider(json!({field: invalid}));
        assert_eq!(
            ada.set_provider(&provider, SECRET_ACCESS_KEY).await,
            error(400, "invalid_input"),
            "{field}: {invalid}"
        );
    }
    for invalid in ["", "a b", "a\nb"] {
        assert_eq!(
            ada.set_provider(&provider(json!({})), invalid).await,
            error(400, "invalid_input")
        );
    }
    assert_eq!(ada.backup().await["provider"], Value::Null);
}

#[tokio::test]
async fn provider_starts_only_after_its_check() {
    let ada = SignedInAda::new(Value::Null).await;
    ada.set_backup_password().await;
    let on = json!({"enabled": true, "s3_enabled": true});
    assert_eq!(
        ada.change_settings(on.clone()).await,
        not_ready(),
        "no provider"
    );
    assert_eq!(
        ada.set_provider(&provider(json!({})), SECRET_ACCESS_KEY)
            .await,
        done()
    );
    assert_eq!(
        ada.change_settings(on.clone()).await,
        not_ready(),
        "not checked"
    );
    let backup = ada.backup().await;
    assert_eq!(backup["provider"], provider(json!({})));
    assert_eq!(backup["provider_check"]["state"], "pending");
    assert!(!backup.to_string().contains(SECRET_ACCESS_KEY));

    let report = async |error: &str| {
        ada.test_database
            .execute_as_admin(&format!(
                "UPDATE core.backup_state SET s3_checked_request = s3_check_requested_at, s3_check_error = {error}"
            ))
            .await;
    };
    report("'wrong_key'").await;
    assert_eq!(
        ada.change_settings(on.clone()).await,
        not_ready(),
        "failed check"
    );
    report("NULL").await;
    assert_eq!(ada.change_settings(on.clone()).await, done());

    // Another key: the provider stays on, and the results of the same place stay. Another place has none.
    ada.test_database
        .execute_as_admin(
            "UPDATE core.backup_targets SET last_run_at = now(), last_success_at = now()",
        )
        .await;
    assert_eq!(
        ada.set_provider(&provider(json!({"access_key_id": "new"})), "new")
            .await,
        done()
    );
    let backup = ada.backup().await;
    assert_eq!(backup["provider_check"]["state"], "pending");
    assert_eq!(backup["settings"]["s3_enabled"], true);
    assert_ne!(backup["s3"]["last_success_at"], Value::Null);
    assert_eq!(ada.change_settings(on).await, done(), "it is on already");
    assert_eq!(
        ada.set_provider(&provider(json!({"bucket": "other"})), "new")
            .await,
        done()
    );
    let backup = ada.backup().await;
    assert_eq!(backup["s3"]["last_success_at"], Value::Null);
    assert_ne!(backup["disk"]["last_success_at"], Value::Null);
}

#[tokio::test]
async fn healthchecks_address_is_set_and_removed_but_never_shown() {
    let ada = SignedInAda::new(Value::Null).await;
    assert_eq!(ada.set_healthchecks(json!(HEALTHCHECKS_URL)).await, done());
    let backup = ada.backup().await;
    assert_eq!(backup["healthchecks_set"], true);
    assert!(!backup.to_string().contains("hc.example.com"), "{backup}");

    assert_eq!(ada.set_healthchecks(Value::Null).await, done());
    assert_eq!(ada.backup().await["healthchecks_set"], false);
}

#[tokio::test]
async fn healthchecks_address_has_limits() {
    let ada = SignedInAda::new(Value::Null).await;
    let too_long = format!("https://hc.example.com/{}", "a".repeat(500));
    for address in [
        "",
        "http://hc.example.com/ping",
        "hc.example.com/ping",
        "https://",
        "https:///ping",
        "https://user@hc.example.com/ping",
        "https://user:secret@hc.example.com/ping",
        "https://hc.example.com/ping?token=1",
        "https://hc.example.com/ping#part",
        "https://hc.example.com/ping\n",
        "https://hc.example.com/ping\nurl = x",
        "https://hc.example.com/pi ng",
        "https://hc.example.com/\"",
        &too_long,
    ] {
        let answer = ada.set_healthchecks(json!(address)).await;
        assert_eq!(answer, error(400, "invalid_input"), "{address}");
    }
    assert_eq!(ada.backup().await["healthchecks_set"], false);
    for address in [
        "https://hc-ping.example.com/01234567-89ab-cdef-0123-456789abcdef",
        "https://example.com:8443/hc/ping/ping-key/private-cloud_1/",
    ] {
        assert_eq!(
            ada.set_healthchecks(json!(address)).await,
            done(),
            "{address}"
        );
    }
}

#[tokio::test]
async fn unconfirmed_password_expires() {
    let ada = SignedInAda::new(Value::Null).await;
    let (_, id) = ada.create_password().await;
    ada.test_database
        .execute_as_admin(
            "UPDATE core.backup_secrets SET pending_since = now() - interval '15 minutes'",
        )
        .await;
    assert_eq!(ada.confirm_password(&id).await, not_ready());
}

#[tokio::test]
async fn password_in_use_cannot_be_replaced() {
    let ada = SignedInAda::new(Value::Null).await;
    ada.set_backup_password().await;
    let (_, id) = ada.create_password().await;
    ada.test_database
        .execute_as_admin("UPDATE core.backup_secrets SET password_in_use = true")
        .await;
    assert_eq!(ada.confirm_password(&id).await, not_ready());
    assert_eq!(
        ada.change("POST", "/backup/password", json!({})).await,
        not_ready()
    );
    assert_eq!(ada.backup().await["password"], "in_use");
}

/// The Admin is the User with the most rights in the Core. Even as this User it cannot read a secret.
#[tokio::test]
async fn database_refuses_that_the_core_reads_a_secret() {
    let ada = SignedInAda::new(Value::Null).await;
    ada.set_backup_password().await;
    let admin_id: String = ada
        .test_database
        .fetch_as_admin("SELECT id::text FROM core.users")
        .await;
    for statement in [
        "SELECT password FROM core.backup_secrets",
        "SELECT pending_password FROM core.backup_secrets",
        "SELECT s3_secret_access_key FROM core.backup_secrets",
        "SELECT healthchecks_url FROM core.backup_secrets",
        "UPDATE core.backup_secrets SET healthchecks_url = healthchecks_url",
        "SELECT backup_secrets::text FROM core.backup_secrets",
        "UPDATE core.backup_secrets SET pending_password = 'x' RETURNING pending_password",
        "UPDATE core.backup_secrets SET pending_password = password",
        "UPDATE core.backup_secrets SET password = 'x'",
        "UPDATE core.backup_secrets SET password_in_use = false",
        "SET ROLE core_backup",
    ] {
        let mut transaction = begin_as(&ada.test_database, &admin_id).await;
        let refusal = sqlx::query(statement).execute(&mut *transaction).await;
        let code = refusal.unwrap_err().into_database_error().unwrap();
        assert_eq!(code.code().unwrap(), "42501", "{statement}"); // insufficient_privilege
    }
}

/// The service reads everything, but changes nothing except its own report.
#[tokio::test]
async fn role_of_the_service_cannot_change_data() {
    let ada = SignedInAda::new(Value::Null).await;
    let options: PgConnectOptions = ada.test_database.backup_url().parse().unwrap();
    let mut service = options.connect().await.unwrap();
    let users: i64 = sqlx::query_scalar("SELECT count(*) FROM core.users")
        .fetch_one(&mut service)
        .await
        .unwrap();
    assert_eq!(users, 1);
    for statement in [
        "DELETE FROM core.users",
        "UPDATE core.backup_settings SET enabled = true",
        "UPDATE core.backup_secrets SET password = 'x'",
        "INSERT INTO core.setup_code (code_hash, expires_at) VALUES ('x', now())",
        "CREATE TABLE core.new_table ()",
    ] {
        let refusal = sqlx::query(statement).execute(&mut service).await;
        let code = refusal.unwrap_err().into_database_error().unwrap();
        assert_eq!(code.code().unwrap(), "42501", "{statement}");
    }
}

#[tokio::test]
async fn runs_are_planned_in_the_time_zone_of_the_admin() {
    let test_database = TestDatabase::migrated().await;
    for (moment, interval, start_time, time_zone, expected) in [
        // In winter 1:00 in Berlin is 0:00 UTC, in summer 23:00 UTC of the day before.
        (
            "2027-01-15 00:00",
            "daily",
            "01:00",
            "Europe/Berlin",
            "2027-01-15 00:00",
        ),
        (
            "2027-01-14 23:59",
            "daily",
            "01:00",
            "Europe/Berlin",
            "2027-01-14 00:00",
        ),
        (
            "2027-07-15 12:00",
            "daily",
            "01:00",
            "Europe/Berlin",
            "2027-07-14 23:00",
        ),
        (
            "2027-01-15 12:59",
            "every_12_hours",
            "01:00",
            "UTC",
            "2027-01-15 01:00",
        ),
        (
            "2027-01-15 13:00",
            "every_12_hours",
            "01:00",
            "UTC",
            "2027-01-15 13:00",
        ),
        // 22:00, 4:00, 10:00 and 16:00
        (
            "2027-01-15 09:00",
            "every_6_hours",
            "22:00",
            "UTC",
            "2027-01-15 04:00",
        ),
        // 2027-01-17 is a Sunday.
        (
            "2027-01-17 00:59",
            "weekly",
            "01:00",
            "UTC",
            "2027-01-10 01:00",
        ),
        (
            "2027-01-17 01:00",
            "weekly",
            "01:00",
            "UTC",
            "2027-01-17 01:00",
        ),
    ] {
        let planned: String = test_database
            .fetch_as_admin(&format!(
                "SELECT to_char(core.last_planned_backup('{moment} UTC', '{interval}', '{start_time}', '{time_zone}')
                                AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI')"
            ))
            .await;
        assert_eq!(planned, expected, "{interval} before {moment}");
    }
}
