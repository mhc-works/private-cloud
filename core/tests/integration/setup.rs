use std::time::Duration;

use axum::Router;
use axum::http::StatusCode;
use serde_json::{Value, json};

use crate::authenticator::SoftwareAuthenticator;
use crate::command_line::issue_setup_code;
use crate::http::{
    ANDROID_FINGERPRINT, FOREIGN_WEB_ORIGINS, RELYING_PARTY_ID, WEB_ORIGIN, core,
    core_without_certificate, error, post, send_to, unreachable_database,
};
use crate::logs::LogBuffer;
use crate::postgres::TestDatabase;

pub const CEREMONY_VALIDITY: Duration = Duration::from_secs(5 * 60);
const MAXIMUM_CEREMONIES: usize = 1024;
const SIMULTANEOUS_SETUPS: usize = 8;
/// Meets the loser of the race at different points.
const RACES: usize = 5;

pub struct Fixture {
    pub test_database: TestDatabase,
    pub core: Router,
    code: String,
}

/// A begun Setup: what the app holds between the two steps.
pub struct Begun {
    pub ceremony: String,
    pub options: String,
}

impl Fixture {
    pub async fn new() -> Self {
        let test_database = TestDatabase::migrated().await;
        Self {
            core: core(test_database.database()),
            code: issue_setup_code(&test_database).await,
            test_database,
        }
    }

    pub async fn begin(&self, name: &str) -> Begun {
        let (status, body) = begin(&self.core, name, &self.code).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        Begun {
            ceremony: body["ceremony"].as_str().unwrap().into(),
            options: body["options"].as_str().unwrap().into(),
        }
    }

    async fn complete(&self, ceremony: &str, answer: &str) -> (StatusCode, Value) {
        let body = json!({"ceremony": ceremony, "answer": answer});
        post(&self.core, "/setup/complete", &body).await
    }

    async fn setup_status(&self) -> Value {
        send_to(&self.core, "GET", "/status").await.1["setup"].clone()
    }

    async fn counts(&self) -> Vec<i64> {
        self.test_database
            .fetch_as_admin(
                "SELECT ARRAY[(SELECT count(*) FROM core.setup), (SELECT count(*) FROM core.users),
                   (SELECT count(*) FROM core.passkeys), (SELECT count(*) FROM core.sessions)]",
            )
            .await
    }
}

async fn begin(core: &Router, name: &str, code: &str) -> (StatusCode, Value) {
    post(core, "/setup/begin", &json!({"name": name, "code": code})).await
}

/// Moves the clock of the Core, not the one of Postgres.
pub async fn advance_clock(duration: Duration) {
    tokio::time::pause();
    tokio::time::advance(duration).await;
    tokio::time::resume();
}

#[tokio::test]
async fn first_user_becomes_admin_with_passkey_and_session() {
    let fixture = Fixture::new().await;
    let begun = fixture.begin("  Ada ").await;
    let answer = SoftwareAuthenticator::new().register(&begun.options);
    let (status, body) = fixture.complete(&begun.ceremony, &answer).await;

    assert_eq!(status, StatusCode::OK, "{body}");
    let token = body["token"].as_str().unwrap();
    assert!(token.len() >= 43, "256 bits in Base64");
    assert_eq!(fixture.counts().await, [1, 1, 1, 1]);
    let user: String = fixture
        .test_database
        .fetch_as_admin("SELECT name || '/' || role FROM core.users")
        .await;
    assert_eq!(user, "Ada/admin");
    let stores_only_the_hash: bool = fixture
        .test_database
        .fetch_as_admin(&format!(
            "SELECT token_hash = sha256('{token}') FROM core.sessions"
        ))
        .await;
    assert!(stores_only_the_hash);
    assert_eq!(fixture.setup_status().await, "completed");
}

#[tokio::test]
async fn setup_works_from_the_web_app_without_a_certificate_of_the_android_app() {
    let mut fixture = Fixture::new().await;
    fixture.core = core_without_certificate(fixture.test_database.database());
    let begun = fixture.begin("Ada").await;
    let mut authenticator = SoftwareAuthenticator::new();
    authenticator.origin = WEB_ORIGIN.into();
    let answer = authenticator.register(&begun.options);
    let (status, body) = fixture.complete(&begun.ceremony, &answer).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn options_require_user_verification_and_a_discoverable_credential() {
    let fixture = Fixture::new().await;
    let options: Value = serde_json::from_str(&fixture.begin("Ada").await.options).unwrap();
    assert_eq!(options["rp"]["id"], RELYING_PARTY_ID);
    assert_eq!(options["user"]["name"], "Ada");
    let selection = &options["authenticatorSelection"];
    assert_eq!(selection["userVerification"], "required");
    assert_eq!(selection["residentKey"], "required");
    assert_eq!(selection["requireResidentKey"], true);
    assert_eq!(selection["authenticatorAttachment"], Value::Null);
}

#[tokio::test]
async fn setup_is_locked_after_the_first_user() {
    let fixture = Fixture::new().await;
    let late = fixture.begin("Eve").await;
    let begun = fixture.begin("Ada").await;
    let answer = SoftwareAuthenticator::new().register(&begun.options);
    fixture.complete(&begun.ceremony, &answer).await;

    let late_answer = SoftwareAuthenticator::new().register(&late.options);
    let completed = error(409, "setup_completed");
    assert_eq!(
        fixture.complete(&late.ceremony, &late_answer).await,
        completed
    );
    assert_eq!(fixture.complete("unknown", "").await, completed);
    let restarted_core = core(fixture.test_database.database());
    for core in [&fixture.core, &restarted_core] {
        assert_eq!(begin(core, "Eve", &fixture.code).await, completed);
    }
    assert_eq!(fixture.counts().await, [1, 1, 1, 1]);
}

#[tokio::test(flavor = "multi_thread")]
async fn simultaneous_completions_create_exactly_one_user() {
    for _ in 0..RACES {
        let fixture = Fixture::new().await;
        let mut completions = tokio::task::JoinSet::new();
        let mut bodies = Vec::new();
        for _ in 0..SIMULTANEOUS_SETUPS {
            let begun = fixture.begin("Ada").await;
            let answer = SoftwareAuthenticator::new().register(&begun.options);
            bodies.push(json!({"ceremony": begun.ceremony, "answer": answer}));
        }
        for body in bodies {
            let core = fixture.core.clone();
            completions.spawn(async move { post(&core, "/setup/complete", &body).await });
        }
        let mut statuses: Vec<u16> = completions
            .join_all()
            .await
            .into_iter()
            .map(|(status, _)| status.as_u16())
            .collect();
        statuses.sort_unstable();
        let mut expected = [409; SIMULTANEOUS_SETUPS];
        expected[0] = 200;
        assert_eq!(statuses, expected);
        assert_eq!(fixture.counts().await, [1, 1, 1, 1]);
    }
}

#[tokio::test]
async fn code_is_accepted_as_people_type_it() {
    let fixture = Fixture::new().await;
    let typed = fixture
        .code
        .to_lowercase()
        .replace('-', " ")
        .replace('0', "o")
        .replace('1', "l");
    let (status, body) = begin(&fixture.core, "Ada", &typed).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn invalid_code_is_rejected() {
    let test_database = TestDatabase::migrated().await;
    let core = core(test_database.database());
    let invalid_code = error(403, "invalid_code");
    assert_eq!(begin(&core, "Ada", "").await, invalid_code);

    let replaced = issue_setup_code(&test_database).await;
    let code = issue_setup_code(&test_database).await;
    for wrong in [&replaced, "0000-0000-0000", "ÄÖÜ"] {
        assert_eq!(begin(&core, "Ada", wrong).await, invalid_code, "{wrong}");
    }

    let expires_in_15_minutes: bool = test_database
        .fetch_as_admin(
            "SELECT expires_at BETWEEN now() + interval '14 minutes' AND now() + interval '15 minutes'
               FROM core.setup_code",
        )
        .await;
    assert!(expires_in_15_minutes);
    test_database
        .execute_as_admin("UPDATE core.setup_code SET expires_at = now()")
        .await;
    assert_eq!(begin(&core, "Ada", &code).await, invalid_code);
}

#[tokio::test]
async fn code_must_still_be_valid_at_the_end() {
    let fixture = Fixture::new().await;
    for invalidate in [
        "UPDATE core.setup_code SET expires_at = now()",
        "UPDATE core.setup_code SET expires_at = now() + interval '1 minute', code_hash = ''",
    ] {
        let code = issue_setup_code(&fixture.test_database).await;
        let (_, body) = begin(&fixture.core, "Ada", &code).await;
        let answer = SoftwareAuthenticator::new().register(body["options"].as_str().unwrap());
        fixture.test_database.execute_as_admin(invalidate).await;
        assert_eq!(
            fixture
                .complete(body["ceremony"].as_str().unwrap(), &answer)
                .await,
            error(403, "invalid_code")
        );
    }
    assert_eq!(fixture.counts().await, [0, 0, 0, 0]);
    assert_eq!(fixture.setup_status().await, "open");
}

#[tokio::test]
async fn invalid_names_are_rejected() {
    let fixture = Fixture::new().await;
    for name in ["", "  ", "Ada\nLovelace", "A\0", &"ä".repeat(65)] {
        assert_eq!(
            begin(&fixture.core, name, &fixture.code).await,
            error(400, "invalid_input"),
            "{name:?}"
        );
    }
    fixture.begin(&"ä".repeat(64)).await;
}

#[tokio::test]
async fn rejected_passkeys_create_no_user() {
    let fixture = Fixture::new().await;
    let with_origin = |origin: &str| {
        let mut authenticator = SoftwareAuthenticator::new();
        authenticator.origin = origin.into();
        authenticator
    };
    let foreign_app = format!("android:apk-key-hash:{}", "A".repeat(43));
    let mut not_verified = SoftwareAuthenticator::new();
    not_verified.verifies_user = false;
    let replacement = |field: &str, value: Value| Some((field.to_owned(), value));
    for (reason, mut authenticator, replaced_option) in [
        ("foreign app", with_origin(&foreign_app), None),
        ("no user verification", not_verified, None),
        (
            "wrong challenge",
            SoftwareAuthenticator::new(),
            replacement("challenge", "A".repeat(43).into()),
        ),
        (
            "foreign relying party",
            SoftwareAuthenticator::new(),
            replacement("rp", json!({"id": "evil.example"})),
        ),
    ] {
        let begun = fixture.begin("Ada").await;
        let mut options: Value = serde_json::from_str(&begun.options).unwrap();
        if let Some((field, value)) = replaced_option {
            options[field] = value;
        }
        let answer = authenticator.register(&options.to_string());
        assert_eq!(
            fixture.complete(&begun.ceremony, &answer).await,
            error(400, "passkey_rejected"),
            "{reason}"
        );
    }
    for origin in FOREIGN_WEB_ORIGINS {
        let begun = fixture.begin("Ada").await;
        let answer = with_origin(origin).register(&begun.options);
        assert_eq!(
            fixture.complete(&begun.ceremony, &answer).await,
            error(400, "passkey_rejected"),
            "{origin}"
        );
    }
    let begun = fixture.begin("Ada").await;
    assert_eq!(
        fixture.complete(&begun.ceremony, "{").await,
        error(400, "passkey_rejected")
    );
    assert_eq!(fixture.counts().await, [0, 0, 0, 0]);
}

#[tokio::test]
async fn ceremony_works_once_and_for_five_minutes() {
    let fixture = Fixture::new().await;
    let unknown_ceremony = error(400, "unknown_ceremony");
    assert_eq!(fixture.complete("unknown", "").await, unknown_ceremony);

    let begun = fixture.begin("Ada").await;
    let answer = SoftwareAuthenticator::new().register(&begun.options);
    fixture.complete(&begun.ceremony, "{}").await;
    assert_eq!(
        fixture.complete(&begun.ceremony, &answer).await,
        unknown_ceremony
    );

    let expired = fixture.begin("Ada").await;
    let answer = SoftwareAuthenticator::new().register(&expired.options);
    advance_clock(CEREMONY_VALIDITY).await;
    assert_eq!(
        fixture.complete(&expired.ceremony, &answer).await,
        unknown_ceremony
    );

    let in_time = fixture.begin("Ada").await;
    let answer = SoftwareAuthenticator::new().register(&in_time.options);
    advance_clock(CEREMONY_VALIDITY - Duration::from_secs(30)).await;
    assert_eq!(
        fixture.complete(&in_time.ceremony, &answer).await.0,
        StatusCode::OK
    );
}

#[tokio::test]
async fn oldest_ceremony_gives_way_when_the_store_is_full() {
    let fixture = Fixture::new().await;
    let oldest = fixture.begin("Ada").await;
    let second = fixture.begin("Ada").await;
    for _ in 0..MAXIMUM_CEREMONIES - 1 {
        fixture.begin("Ada").await;
    }
    assert_eq!(
        fixture.complete(&oldest.ceremony, "").await,
        error(400, "unknown_ceremony")
    );
    assert_eq!(
        fixture.complete(&second.ceremony, "").await,
        error(400, "passkey_rejected")
    );
}

#[tokio::test]
async fn asset_links_share_only_passkeys_with_the_app() {
    let path = "/.well-known/assetlinks.json";
    assert_eq!(
        send_to(&core(unreachable_database()), "GET", path).await,
        (
            StatusCode::OK,
            json!([{
                "relation": ["delegate_permission/common.get_login_creds"],
                "target": {
                    "namespace": "android_app",
                    "package_name": "com.mhc_works.privatecloud",
                    "sha256_cert_fingerprints": [ANDROID_FINGERPRINT],
                },
            }])
        )
    );
    let without_certificate = core_without_certificate(unreachable_database());
    assert_eq!(
        send_to(&without_certificate, "GET", path).await,
        (StatusCode::OK, json!([]))
    );
}

#[tokio::test]
async fn setup_is_unavailable_without_database() {
    let without_database = core(unreachable_database());
    let unavailable = error(503, "unavailable");
    assert_eq!(
        begin(&without_database, "Ada", "AAAA-AAAA-AAAA").await,
        unavailable
    );
    let body = json!({"ceremony": "unknown", "answer": ""});
    assert_eq!(
        post(&without_database, "/setup/complete", &body).await,
        unavailable
    );
}

#[tokio::test]
async fn log_contains_neither_name_nor_code_nor_answer_nor_token() {
    let fixture = Fixture::new().await;
    let log = LogBuffer::default();
    let guard = log.capture();
    begin(&fixture.core, "SecretName", "SECRET-CODE").await;
    let rejected = fixture.begin("SecretName").await;
    fixture.complete(&rejected.ceremony, "SecretAnswer").await;
    let begun = fixture.begin("SecretName").await;
    let answer = SoftwareAuthenticator::new().register(&begun.options);
    let (_, body) = fixture.complete(&begun.ceremony, &answer).await;
    drop(guard);

    let text = log.text();
    assert_eq!(text.lines().count(), 5, "{text}");
    let answer: Value = serde_json::from_str(&answer).unwrap();
    for content in [
        "Secret",
        "SECRET",
        &fixture.code,
        &fixture.code.replace('-', ""),
        &begun.ceremony,
        answer["id"].as_str().unwrap(),
        answer["response"]["clientDataJSON"].as_str().unwrap(),
        body["token"].as_str().unwrap(),
    ] {
        assert!(!text.contains(content), "{content}: {text}");
    }
}
