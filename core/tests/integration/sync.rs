use axum::Router;
use axum::http::StatusCode;
use serde_json::{Value, json};
use sqlx::types::Uuid;

use crate::http::{core, error, send_json_with_token, send_with_token};
use crate::logs::LogBuffer;
use crate::postgres::TestDatabase;

const ADA: &str = "00000000-0000-0000-0000-00000000000a";
const BOB: &str = "00000000-0000-0000-0000-00000000000b";
pub const MAXIMUM_CONTENT_BYTES: usize = 256 * 1024;
const MAXIMUM_PUSH_BYTES: usize = 1024 * 1024;

/// A device of a User.
#[derive(Clone)]
pub struct Device {
    core: Router,
    token: &'static str,
}

pub struct Users {
    pub test_database: TestDatabase,
    pub ada: Device,
    pub bob: Device,
}

impl Users {
    pub async fn new() -> Self {
        let test_database = TestDatabase::migrated().await;
        test_database
            .execute_as_admin(&format!(
                "INSERT INTO core.users (id, name, role) VALUES ('{ADA}', 'Ada', 'admin'), ('{BOB}', 'Bob', 'user');
                 INSERT INTO core.sessions (user_id, token_hash)
                   VALUES ('{ADA}', sha256('ada')), ('{BOB}', sha256('bob'));"
            ))
            .await;
        let core = core(test_database.database());
        let device = |token| Device {
            core: core.clone(),
            token,
        };
        Self {
            ada: device("ada"),
            bob: device("bob"),
            test_database,
        }
    }
}

impl Device {
    async fn try_push(&self, revisions: &[Value]) -> (StatusCode, Value) {
        let body = json!({ "revisions": revisions });
        send_json_with_token(&self.core, "POST", "/sync/push", self.token, &body).await
    }

    /// Outcome or rejection of each Revision.
    pub async fn push(&self, revisions: &[Value]) -> Vec<String> {
        let (status, body) = self.try_push(revisions).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let results = body["results"].as_array().unwrap();
        assert_eq!(results.len(), revisions.len());
        let words = results.iter().zip(revisions).map(|(result, revision)| {
            assert_eq!(result["revision_id"], revision["id"]);
            assert_eq!(
                result["outcome"] == "rejected",
                !result["rejection"].is_null()
            );
            let word = result["rejection"].as_str().or(result["outcome"].as_str());
            word.unwrap().to_owned()
        });
        words.collect()
    }

    pub async fn changes(&self, since: i64) -> Value {
        let path = format!("/sync/changes?since={since}");
        let (status, body) = send_with_token(&self.core, "GET", &path, self.token).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body
    }

    /// The only Item of the User.
    pub async fn item(&self) -> Value {
        let changes = self.changes(0).await;
        assert_eq!(changes["items"].as_array().unwrap().len(), 1, "{changes}");
        changes["items"][0].clone()
    }
}

pub fn new_id() -> String {
    Uuid::from_u128(rand::random()).to_string()
}

pub fn revision(item_id: &str, parent: Option<&Value>, content: &str) -> Value {
    json!({
        "id": new_id(), "item_id": item_id, "module": "checklists", "item_type": "checklist",
        "parent_id": parent.map(|parent| &parent["id"]), "encoding": "json", "content": content, "deleted": false,
    })
}

pub fn with(mut revision: Value, field: &str, value: impl Into<Value>) -> Value {
    revision[field] = value.into();
    revision
}

fn contents(versions: &Value) -> Vec<&str> {
    let versions = versions.as_array().unwrap().iter();
    versions
        .map(|version| version["content"].as_str().unwrap())
        .collect()
}

fn item_ids(changes: &Value) -> Vec<&str> {
    let items = changes["items"].as_array().unwrap().iter();
    items.map(|item| item["id"].as_str().unwrap()).collect()
}

#[tokio::test]
async fn second_device_fetches_what_the_first_sent() {
    let ada = Users::new().await.ada;
    let item_id = new_id();
    let first = revision(&item_id, None, r#"{"title":"Trip","unknown":1.50}"#);
    let second = revision(&item_id, Some(&first), r#"{"title":"Trip to Rome"}"#);
    assert_eq!(
        ada.push(&[first.clone(), second.clone()]).await,
        ["accepted", "accepted"]
    );

    let changes = ada.changes(0).await;
    let created_at = &changes["items"][0]["revision"]["created_at"];
    assert!(created_at.as_str().unwrap().ends_with('Z'), "{created_at}");
    assert_eq!(
        changes,
        json!({
            "data_state": changes["data_state"],
            "reload_required": false,
            "items": [{
                "id": item_id, "module": "checklists", "item_type": "checklist", "conflicts": [],
                "revision": {
                    "id": second["id"], "parent_id": first["id"], "merged_parent_id": null, "encoding": "json",
                    "content": r#"{"title":"Trip to Rome"}"#, "deleted": false, "created_at": created_at,
                },
            }],
            "last_change": 2, "has_more": false,
        })
    );
    let nothing_new = ada.changes(2).await;
    assert_eq!(
        nothing_new,
        json!({
            "data_state": changes["data_state"], "reload_required": false, "items": [], "last_change": 2,
            "has_more": false,
        })
    );
}

#[tokio::test]
async fn same_revision_sent_twice_changes_nothing() {
    let users = Users::new().await;
    let item_id = new_id();
    let first = revision(&item_id, None, "first");
    let second = revision(&item_id, Some(&first), "second");
    let stale = revision(&item_id, Some(&first), "stale");
    let all = [first, second, stale];
    assert_eq!(
        users.ada.push(&all).await,
        ["accepted", "accepted", "conflict"]
    );
    let changes = users.ada.changes(0).await;

    assert_eq!(
        users.ada.push(&all).await,
        ["accepted", "accepted", "conflict"]
    );
    assert_eq!(users.ada.changes(0).await, changes);
    let revisions: i64 = users
        .test_database
        .fetch_as_admin("SELECT count(*) FROM core.revisions")
        .await;
    assert_eq!(revisions, 3);
}

#[tokio::test]
async fn outdated_revision_opens_a_conflict_with_all_versions() {
    let ada = Users::new().await.ada;
    let item_id = new_id();
    let base = revision(&item_id, None, "base");
    let current = revision(&item_id, Some(&base), "current");
    let stale = revision(&item_id, Some(&base), "stale");
    let third = revision(&item_id, Some(&base), "third");
    ada.push(&[base, current.clone(), stale.clone()]).await;
    assert_eq!(ada.push(&[third]).await, ["conflict"]);

    let item = ada.item().await;
    assert_eq!(item["revision"]["content"], "current");
    assert_eq!(item["conflicts"].as_array().unwrap().len(), 1);
    assert_eq!(
        contents(&item["conflicts"][0]["versions"]),
        ["stale", "third"]
    );

    // Both devices go on before the User decides: each version gives way to its successor.
    let newer = revision(&item_id, Some(&current), "newer");
    let newer_stale = revision(&item_id, Some(&stale), "newer stale");
    assert_eq!(
        ada.push(&[newer, newer_stale]).await,
        ["accepted", "conflict"]
    );
    let item = ada.item().await;
    assert_eq!(item["revision"]["content"], "newer");
    assert_eq!(
        contents(&item["conflicts"][0]["versions"]),
        ["third", "newer stale"]
    );
}

/// Several devices send at once while another one follows the changes with the number of its last answer.
#[tokio::test(flavor = "multi_thread")]
async fn no_device_misses_a_change_when_others_send_at_the_same_time() {
    const DEVICES: usize = 4;
    const ITEMS_PER_DEVICE: usize = 25;
    let users = Users::new().await;
    let senders: Vec<_> = (0..DEVICES)
        .map(|_| {
            let device = users.ada.clone();
            tokio::spawn(async move {
                for _ in 0..ITEMS_PER_DEVICE {
                    let outcome = device.push(&[revision(&new_id(), None, "content")]).await;
                    assert_eq!(outcome, ["accepted"]);
                }
            })
        })
        .collect();

    let mut seen = Vec::new();
    let mut since = 0;
    loop {
        let all_sent = senders.iter().all(|sender| sender.is_finished());
        let changes = users.ada.changes(since).await;
        since = changes["last_change"].as_i64().unwrap();
        seen.extend(item_ids(&changes).into_iter().map(str::to_owned));
        if all_sent && changes["has_more"] == false {
            break;
        }
    }
    for sender in senders {
        sender.await.unwrap();
    }
    assert_eq!(seen.len(), DEVICES * ITEMS_PER_DEVICE);
}

#[tokio::test]
async fn user_neither_sees_nor_changes_items_of_another_user() {
    let users = Users::new().await;
    let item_id = new_id();
    let item_of_ada = revision(&item_id, None, "of Ada");
    users.ada.push(std::slice::from_ref(&item_of_ada)).await;
    let before = users.ada.changes(0).await;

    let own_item_id = new_id();
    let own = revision(&own_item_id, None, "own");
    for (attack, answer) in [
        (revision(&item_id, None, "attack"), "id_taken"),
        (
            revision(&item_id, Some(&item_of_ada), "attack"),
            "unknown_parent",
        ),
        (
            revision(&own_item_id, Some(&item_of_ada), "attack"),
            "unknown_parent",
        ),
        (item_of_ada.clone(), "id_taken"),
        (
            with(own.clone(), "id", item_of_ada["id"].clone()),
            "id_taken",
        ),
    ] {
        assert_eq!(
            users.bob.push(std::slice::from_ref(&attack)).await,
            [answer],
            "{attack}"
        );
    }
    assert_eq!(users.bob.changes(0).await["items"], json!([]));
    assert_eq!(users.ada.changes(0).await, before);

    assert_eq!(users.bob.push(&[own]).await, ["accepted"]);
    assert_eq!(item_ids(&users.bob.changes(0).await), [own_item_id]);
    assert_eq!(users.ada.changes(0).await, before);
}

/// The same, past the API: what a bug in a query could reach.
#[tokio::test]
async fn row_level_security_separates_the_users_in_every_table() {
    let users = Users::new().await;
    let item_id = new_id();
    let base = revision(&item_id, None, "base");
    let current = revision(&item_id, Some(&base), "current");
    let stale = revision(&item_id, Some(&base), "stale");
    users.ada.push(&[base.clone(), current, stale]).await;

    let bob = private_cloud_core::database::UserId(BOB.parse().unwrap());
    let database = users.test_database.database();
    for table in ["change_counters", "items", "revisions", "conflict_versions"] {
        let query = format!("SELECT count(*) FROM core.{table}");
        let all: i64 = users.test_database.fetch_as_admin(&query).await;
        assert!(all > 0, "{table}");
        let mut transaction = database.begin_for_user(bob).await.unwrap();
        let visible: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(query))
            .fetch_one(&mut *transaction)
            .await
            .unwrap();
        assert_eq!(visible, 0, "{table}");
    }

    let revision_id = base["id"].as_str().unwrap();
    for statement in [
        format!("INSERT INTO core.change_counters VALUES ('{ADA}', 9)"),
        format!(
            "INSERT INTO core.items VALUES (gen_random_uuid(), '{ADA}', 'm', 't', gen_random_uuid(), 9)"
        ),
        format!(
            "INSERT INTO core.revisions (id, item_id, encoding, content, deleted, merged, author_id)
               VALUES (gen_random_uuid(), '{item_id}', 'e', '', false, true, '{BOB}')"
        ),
        format!(
            "INSERT INTO core.conflict_versions (item_id, revision_id) VALUES ('{item_id}', '{revision_id}')"
        ),
    ] {
        let mut transaction = database.begin_for_user(bob).await.unwrap();
        let refusal = sqlx::query(sqlx::AssertSqlSafe(statement.clone()))
            .execute(&mut *transaction)
            .await
            .unwrap_err()
            .to_string();
        assert!(
            refusal.contains("row-level security"),
            "{statement}: {refusal}"
        );
    }
}

#[tokio::test]
async fn item_with_unknown_encoding_is_sent_fetched_and_deleted() {
    let ada = Users::new().await.ada;
    let item_id = new_id();
    let first = with(revision(&item_id, None, "AAEC/w=="), "encoding", "sealed/9");
    let deletion = with(
        revision(&item_id, Some(&first), "AAEC/w=="),
        "encoding",
        "sealed/9",
    );
    let deletion = with(deletion, "deleted", true);
    assert_eq!(ada.push(&[first]).await, ["accepted"]);
    let fetched = &ada.item().await["revision"];
    assert_eq!(
        (&fetched["encoding"], &fetched["content"]),
        (&"sealed/9".into(), &"AAEC/w==".into())
    );
    assert_eq!(ada.push(&[deletion]).await, ["accepted"]);
    assert_eq!(ada.item().await["revision"]["deleted"], true);
}

#[tokio::test]
async fn revisions_that_do_not_fit_are_rejected_one_by_one() {
    let ada = Users::new().await.ada;
    let item_id = new_id();
    let first = revision(&item_id, None, &"a".repeat(MAXIMUM_CONTENT_BYTES));
    let next = revision(&item_id, Some(&first), "next");
    let other = revision(&new_id(), None, "other");
    let revisions = [
        first.clone(),
        revision(&new_id(), None, &"a".repeat(MAXIMUM_CONTENT_BYTES + 1)),
        revision(&new_id(), None, "nul \0"),
        with(other.clone(), "module", ""),
        with(other.clone(), "item_type", "a".repeat(65)),
        with(other.clone(), "encoding", "Ä"),
        with(next.clone(), "module", "notes"),
        with(next.clone(), "parent_id", new_id()),
        with(first, "item_id", new_id()),
        next,
    ];
    let answers = [
        "accepted",
        "too_large",
        "invalid",
        "invalid",
        "invalid",
        "invalid",
        "invalid",
        "unknown_parent",
        "id_taken",
        "accepted",
    ];
    assert_eq!(ada.push(&revisions).await, answers);
    assert_eq!(ada.item().await["revision"]["content"], "next");
}

#[tokio::test]
async fn request_has_at_most_100_revisions_and_1_mb() {
    let ada = Users::new().await.ada;
    let revisions = vec![revision(&new_id(), None, ""); 101];
    assert_eq!(ada.try_push(&revisions).await, error(400, "invalid_input"));
    assert_eq!(ada.push(&revisions[1..]).await, ["accepted"; 100]);

    // The unknown field fills the request exactly up to the limit.
    let body = |fill: usize| json!({ "revisions": [], "fill": "a".repeat(fill) });
    let fill = MAXIMUM_PUSH_BYTES - body(0).to_string().len();
    for (fill, expected) in [(fill, StatusCode::OK), (fill + 1, StatusCode::BAD_REQUEST)] {
        let (status, _) =
            send_json_with_token(&ada.core, "POST", "/sync/push", ada.token, &body(fill)).await;
        assert_eq!(status, expected);
    }
}

#[tokio::test]
async fn changes_come_in_pages() {
    let ada = Users::new().await.ada;
    let small: Vec<Value> = (0..100).map(|_| revision(&new_id(), None, "")).collect();
    ada.push(&small).await;
    let mut expected: Vec<String> = small
        .iter()
        .map(|sent| sent["item_id"].as_str().unwrap().to_owned())
        .collect();
    for _ in 0..6 {
        let large = revision(&new_id(), None, &"a".repeat(MAXIMUM_CONTENT_BYTES));
        expected.push(large["item_id"].as_str().unwrap().to_owned());
        assert_eq!(ada.push(&[large]).await, ["accepted"]);
    }

    let mut since = 0;
    let mut seen = Vec::new();
    let mut page_sizes = Vec::new();
    loop {
        let page = ada.changes(since).await;
        since = page["last_change"].as_i64().unwrap();
        page_sizes.push(item_ids(&page).len());
        seen.extend(item_ids(&page).into_iter().map(str::to_owned));
        if page["has_more"] == false {
            break;
        }
    }
    assert_eq!(page_sizes, [100, 4, 2]);
    assert_eq!(seen, expected);
}

#[tokio::test]
async fn number_above_every_number_of_the_core_requires_a_reload() {
    let ada = Users::new().await.ada;
    let data_state = &ada.changes(0).await["data_state"];
    let reload = json!({
        "data_state": data_state, "reload_required": true, "items": [], "last_change": 0, "has_more": false,
    });
    assert_eq!(ada.changes(1).await, reload);
    ada.push(&[revision(&new_id(), None, "")]).await;
    assert_eq!(ada.changes(2).await, reload);
    assert_eq!(ada.changes(1).await["reload_required"], false);
}

#[tokio::test]
async fn broken_numbers_answer_with_a_code() {
    let ada = Users::new().await.ada;
    for since in ["-1", "x", "", "9223372036854775808"] {
        let path = format!("/sync/changes?since={since}");
        let answer = send_with_token(&ada.core, "GET", &path, ada.token).await;
        assert_eq!(answer, error(400, "invalid_input"), "{since}");
    }
}

#[tokio::test]
async fn log_contains_no_content() {
    let users = Users::new().await;
    let log = LogBuffer::default();
    let _guard = log.capture();
    let sent = with(revision(&new_id(), None, "SECRET"), "encoding", "secret");
    let broken = with(revision(&new_id(), None, "SECRET\0"), "module", "secret");
    users.ada.push(&[sent.clone(), broken]).await;
    users.ada.changes(0).await;
    // A failing query
    users
        .test_database
        .execute_as_admin("DROP TABLE core.conflict_versions")
        .await;
    let next = revision(sent["item_id"].as_str().unwrap(), Some(&sent), "SECRET");
    assert_eq!(users.ada.try_push(&[next]).await, error(503, "unavailable"));

    let text = log.text();
    assert!(
        text.contains("/sync/push") && text.contains(r#""error_kind":"query""#),
        "{text}"
    );
    for private in [
        "secret",
        ADA,
        sent["id"].as_str().unwrap(),
        sent["item_id"].as_str().unwrap(),
    ] {
        assert!(!text.to_lowercase().contains(private), "{private}: {text}");
    }
}

/// What a Core in use holds must survive every update since the first version.
#[tokio::test]
async fn update_keeps_users_passkeys_and_sessions() {
    use sqlx::{ConnectOptions, postgres::PgConnectOptions};
    let test_database = TestDatabase::empty().await;
    let options: PgConnectOptions = test_database.admin_url().parse().unwrap();
    let mut owner = options.connect().await.unwrap();
    sqlx::migrate!().run_to(1, &mut owner).await.unwrap();
    test_database
        .execute_as_admin(&format!(
            "INSERT INTO core.users (id, name, role) VALUES ('{ADA}', 'Ada', 'admin');
             INSERT INTO core.setup (first_user_id) VALUES ('{ADA}');
             INSERT INTO core.passkeys (credential_id, user_id, credential) VALUES ('\\x01', '{ADA}', '{{}}');
             INSERT INTO core.sessions (user_id, token_hash) VALUES ('{ADA}', sha256('ada'));"
        ))
        .await;
    let rows = "SELECT concat((SELECT json_agg(users) FROM core.users), (SELECT json_agg(setup) FROM core.setup),
                              (SELECT json_agg(passkeys) FROM core.passkeys),
                              (SELECT jsonb_agg(to_jsonb(sessions) - 'is_persistent') FROM core.sessions))";
    let before: String = test_database.fetch_as_admin(rows).await;

    private_cloud_core::database::migrate(&options)
        .await
        .unwrap();
    assert_eq!(test_database.fetch_as_admin::<String>(rows).await, before);
    let ada = Device {
        core: core(test_database.database()),
        token: "ada",
    };
    assert_eq!(
        ada.push(&[revision(&new_id(), None, "")]).await,
        ["accepted"]
    );
}
