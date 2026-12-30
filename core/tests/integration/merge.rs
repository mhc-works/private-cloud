//! What the Core makes of simultaneous changes to one Item. The first tests follow the table of the merge rules in issue 15.

use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::sync::{Device, MAXIMUM_CONTENT_BYTES, Users, new_id, revision, with};

/// A Checklist "Trip" with the entries `a` "Socks" and `b` "Shoes", unchecked at the time 10, on several devices.
struct Trip {
    users: Users,
    base: Value,
}

impl Trip {
    async fn new() -> Self {
        let users = Users::new().await;
        let content =
            json!({"title": "Trip", "entries": [entry("a", "Socks"), entry("b", "Shoes")]});
        let base = revision(&new_id(), None, &content.to_string());
        assert_eq!(
            users.ada.push(std::slice::from_ref(&base)).await,
            ["accepted"]
        );
        Self { users, base }
    }

    fn device(&self) -> &Device {
        &self.users.ada
    }

    /// What a device sends that knows only the base.
    fn stale(&self, change: impl FnOnce(&mut Value)) -> Value {
        successor(&self.base, change)
    }

    async fn push(&self, revision: &Value) -> String {
        self.device()
            .push(std::slice::from_ref(revision))
            .await
            .remove(0)
    }

    async fn state(&self) -> State {
        State(self.device().item().await)
    }

    /// Sends a change to the current state, with a decision on the versions.
    async fn resolve(&self, versions: &[&str], change: impl FnOnce(&mut Value)) -> String {
        let state = self.state().await;
        self.push(&state.resolution(versions, change)).await
    }
}

/// An Item as a device fetched it.
struct State(Value);

impl State {
    fn content(&self) -> Value {
        serde_json::from_str(self.0["revision"]["content"].as_str().unwrap()).unwrap()
    }

    fn entry(&self, id: &str) -> Option<Value> {
        let content = self.content();
        let mut entries = content["entries"].as_array().unwrap().iter();
        entries.find(|entry| entry["id"] == id).cloned()
    }

    fn text(&self, id: &str) -> Value {
        self.entry(id).unwrap()["text"].clone()
    }

    fn is_deleted(&self) -> bool {
        self.0["revision"]["deleted"].as_bool().unwrap()
    }

    /// Entry, field and contents of the versions of each open Conflict.
    fn conflicts(&self) -> Value {
        let conflicts = self.0["conflicts"].as_array().unwrap().iter();
        let conflicts = conflicts.map(|conflict| {
            let versions = conflict["versions"].as_array().unwrap().iter();
            let contents = versions.map(|version| match version["content"].as_str() {
                Some(content) => serde_json::from_str(content).unwrap_or(content.into()),
                None => Value::Null,
            });
            json!([
                conflict["entry_id"],
                conflict["field"],
                contents.collect::<Value>()
            ])
        });
        conflicts.collect()
    }

    /// Of the only version of the only Conflict.
    fn version_id(&self) -> &str {
        assert_eq!(self.0["conflicts"].as_array().unwrap().len(), 1);
        assert_eq!(
            self.0["conflicts"][0]["versions"].as_array().unwrap().len(),
            1
        );
        self.0["conflicts"][0]["versions"][0]["id"]
            .as_str()
            .unwrap()
    }

    fn successor(&self, change: impl FnOnce(&mut Value)) -> Value {
        let mut parent = self.0["revision"].clone();
        for field in ["module", "item_type"] {
            parent[field] = self.0[field].clone();
        }
        parent["item_id"] = self.0["id"].clone();
        successor(&parent, change)
    }

    fn resolution(&self, versions: &[&str], change: impl FnOnce(&mut Value)) -> Value {
        with(self.successor(change), "resolves", json!(versions))
    }
}

/// `change` gets the content.
fn successor(parent: &Value, change: impl FnOnce(&mut Value)) -> Value {
    let mut content = serde_json::from_str(parent["content"].as_str().unwrap()).unwrap();
    change(&mut content);
    let item_id = parent["item_id"].as_str().unwrap();
    let next = revision(item_id, Some(parent), &content.to_string());
    let next = with(next, "module", parent["module"].clone());
    with(next, "deleted", parent["deleted"].clone())
}

fn deletion(revision: Value) -> Value {
    with(revision, "deleted", true)
}

fn entry(id: &str, text: &str) -> Value {
    json!({"id": id, "text": text, "checked": volatile(false, 10), "position": volatile(1, 10)})
}

fn volatile(value: impl Into<Value>, changed_at: i64) -> Value {
    json!({"value": value.into(), "changed_at": changed_at})
}

const A: usize = 0;
const B: usize = 1;

fn set_text(index: usize, text: &str) -> impl FnOnce(&mut Value) {
    move |content| content["entries"][index]["text"] = text.into()
}

fn set_checked(index: usize, value: bool, changed_at: i64) -> impl FnOnce(&mut Value) {
    move |content| content["entries"][index]["checked"] = volatile(value, changed_at)
}

fn set_title(title: &str) -> impl FnOnce(&mut Value) {
    move |content| content["title"] = title.into()
}

fn remove(index: usize) -> impl FnOnce(&mut Value) {
    move |content| drop(content["entries"].as_array_mut().unwrap().remove(index))
}

fn nothing(_: &mut Value) {}

fn now() -> i64 {
    let since_epoch = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    since_epoch.as_millis().try_into().unwrap()
}

#[tokio::test]
async fn changes_of_different_fields_and_entries_are_merged() {
    for is_reversed in [false, true] {
        let trip = Trip::new().await;
        let one = trip.stale(|content| {
            set_title("Rome")(content);
            set_text(A, "Wool socks")(content);
        });
        let other = trip.stale(|content| {
            set_checked(A, true, 20)(content);
            remove(B)(content);
            content["entries"]
                .as_array_mut()
                .unwrap()
                .push(entry("c", "Hat"));
        });
        let [first, second] = if is_reversed {
            [other, one]
        } else {
            [one, other]
        };
        assert_eq!(trip.push(&first).await, "accepted");
        assert_eq!(trip.push(&second).await, "merged");

        let state = trip.state().await;
        let mut socks = entry("a", "Wool socks");
        socks["checked"] = volatile(true, 20);
        assert_eq!(
            state.content(),
            json!({"title": "Rome", "entries": [socks, entry("c", "Hat")]})
        );
        assert_eq!(state.conflicts(), json!([]));
        assert_eq!(state.0["revision"]["parent_id"], first["id"]);
        assert_eq!(state.0["revision"]["merged_parent_id"], second["id"]);
    }
}

#[tokio::test]
async fn later_change_of_a_volatile_field_wins() {
    for field in ["checked", "position"] {
        for (first, second, winner) in [(20, 30, "second"), (30, 20, "first"), (20, 20, "first")] {
            let trip = Trip::new().await;
            for (value, changed_at) in [("first", first), ("second", second)] {
                let change = trip.stale(|content| {
                    content["entries"][A][field] = volatile(value, changed_at);
                });
                trip.push(&change).await;
            }
            let state = trip.state().await;
            let expected = volatile(winner, first.max(second));
            assert_eq!(state.entry("a").unwrap()[field], expected);
            assert_eq!(state.conflicts(), json!([]));
        }
    }
}

#[tokio::test]
async fn different_texts_at_the_same_place_are_a_conflict() {
    let trip = Trip::new().await;
    trip.push(&trip.stale(set_text(A, "Wool socks"))).await;
    let second = trip.stale(|content| {
        set_text(A, "Thin socks")(content);
        set_text(B, "Boots")(content);
    });
    assert_eq!(trip.push(&second).await, "conflict");
    let state = trip.state().await;
    assert_eq!(state.text("a"), "Wool socks");
    assert_eq!(state.text("b"), "Boots", "the rest is merged");
    assert_eq!(state.conflicts(), json!([["a", "text", ["Thin socks"]]]));

    let trip = Trip::new().await;
    trip.push(&trip.stale(set_title("Rome"))).await;
    assert_eq!(trip.push(&trip.stale(set_title("Paris"))).await, "conflict");
    let state = trip.state().await;
    assert_eq!(state.content()["title"], "Rome");
    assert_eq!(state.conflicts(), json!([[null, "title", ["Paris"]]]));

    let trip = Trip::new().await;
    trip.push(&trip.stale(set_title("Rome"))).await;
    assert_eq!(trip.push(&trip.stale(set_title("Rome"))).await, "merged");
    assert_eq!(trip.state().await.conflicts(), json!([]), "the same text");
}

#[tokio::test]
async fn deleted_entry_with_a_changed_text_is_a_conflict() {
    for is_reversed in [false, true] {
        let trip = Trip::new().await;
        let mut changes = [trip.stale(remove(A)), trip.stale(set_text(A, "Wool socks"))];
        if is_reversed {
            changes.reverse();
        }
        assert_eq!(trip.push(&changes[0]).await, "accepted");
        assert_eq!(trip.push(&changes[1]).await, "conflict");
        let state = trip.state().await;
        assert_eq!(state.text("a"), "Wool socks");
        assert_eq!(state.conflicts(), json!([["a", null, [null]]]));
    }
}

#[tokio::test]
async fn deleted_entry_with_only_changed_volatile_fields_stays_deleted() {
    for is_reversed in [false, true] {
        let trip = Trip::new().await;
        let mut changes = [trip.stale(remove(A)), trip.stale(set_checked(A, true, 20))];
        if is_reversed {
            changes.reverse();
        }
        assert_eq!(trip.push(&changes[0]).await, "accepted");
        assert_eq!(trip.push(&changes[1]).await, "merged");
        let state = trip.state().await;
        assert!(state.entry("a").is_none());
        assert_eq!(state.conflicts(), json!([]));
    }
}

#[tokio::test]
async fn deleted_item_with_a_changed_title_or_text_is_a_conflict() {
    for is_reversed in [false, true] {
        for is_title in [false, true] {
            let trip = Trip::new().await;
            let change = if is_title {
                trip.stale(set_title("Rome"))
            } else {
                trip.stale(set_text(A, "Wool socks"))
            };
            let mut changes = [deletion(trip.stale(nothing)), change.clone()];
            if is_reversed {
                changes.reverse();
            }
            assert_eq!(trip.push(&changes[0]).await, "accepted");
            assert_eq!(trip.push(&changes[1]).await, "conflict");
            let state = trip.state().await;
            assert!(!state.is_deleted());
            assert_eq!(
                state.content().to_string(),
                change["content"].as_str().unwrap()
            );
            assert_eq!(state.conflicts(), json!([[null, null, [null]]]));
        }
    }
}

#[tokio::test]
async fn deleted_item_with_only_changed_volatile_fields_stays_deleted() {
    for is_reversed in [false, true] {
        let trip = Trip::new().await;
        let mut changes = [
            deletion(trip.stale(nothing)),
            trip.stale(set_checked(A, true, 20)),
        ];
        if is_reversed {
            changes.reverse();
        }
        assert_eq!(trip.push(&changes[0]).await, "accepted");
        assert_eq!(trip.push(&changes[1]).await, "merged");
        let state = trip.state().await;
        assert!(state.is_deleted());
        assert_eq!(state.entry("a").unwrap()["checked"], volatile(true, 20));
        assert_eq!(state.conflicts(), json!([]));
    }
}

#[tokio::test]
async fn content_that_the_core_cannot_read_is_a_conflict_of_the_whole_item() {
    let twice = json!({"title": "", "entries": [entry("a", ""), entry("a", "")]});
    let nul = json!({"title": "", "entries": [entry("\0", "")]});
    let nul_field = json!({"\0": "", "entries": []});
    let long_id = json!({"entries": [entry(&"a".repeat(65), "")]});
    let long_field = json!({"a".repeat(65): "", "entries": []});
    let text_as_time =
        json!({"entries": [{"id": "a", "checked": volatile(true, 1), "position": 1}]});
    // Merged with the new title it is too large.
    let fill = "a".repeat(MAXIMUM_CONTENT_BYTES - 400);
    let large = json!({"title": "Trip", "fill": fill, "entries": [entry("a", "Socks"), entry("b", "Shoes")]});
    let unreadable = [
        with(revision("", None, "AAEC/w=="), "encoding", "sealed/9"),
        revision("", None, "{"),
        revision("", None, r#"{"title":"no entries"}"#),
        revision("", None, &twice.to_string()),
        revision("", None, &nul.to_string()),
        revision("", None, &nul_field.to_string()),
        revision("", None, &long_id.to_string()),
        revision("", None, &long_field.to_string()),
        revision("", None, &text_as_time.to_string()),
        revision("", None, &large.to_string()),
    ];
    for sent in unreadable {
        let trip = Trip::new().await;
        let sent = with(sent, "item_id", trip.base["item_id"].clone());
        let sent = with(sent, "parent_id", trip.base["id"].clone());
        trip.push(&trip.stale(set_title(&"Rome".repeat(200)))).await;
        let before = trip.state().await.0["revision"].clone();
        assert_eq!(trip.push(&sent).await, "conflict", "{sent}");

        let state = trip.state().await;
        assert_eq!(state.0["revision"], before);
        let conflict = &state.0["conflicts"][0];
        assert_eq!(
            (&conflict["entry_id"], &conflict["field"]),
            (&Value::Null, &Value::Null)
        );
        assert_eq!(conflict["versions"][0]["content"], sent["content"]);
        assert_eq!(conflict["versions"][0]["encoding"], sent["encoding"]);

        // Its successor has all of it, so it replaces the version even if the Core can read it.
        let next = with(
            trip.stale(set_title("Paris")),
            "parent_id",
            sent["id"].clone(),
        );
        assert_eq!(trip.push(&next).await, "conflict");
        let state = trip.state().await;
        assert_eq!(state.0["revision"], before);
        assert_eq!(
            state.0["conflicts"][0]["versions"][0]["content"],
            next["content"]
        );
        state.version_id();
    }
}

#[tokio::test]
async fn item_of_a_module_without_rules_is_never_merged() {
    let ada = Users::new().await.ada;
    let item_id = new_id();
    let send = |parent: Option<&Value>, content: &str| {
        with(revision(&item_id, parent, content), "module", "notes")
    };
    let base = send(None, r#"{"entries":[]}"#);
    let first = send(Some(&base), r#"{"entries":[],"a":1}"#);
    let second = send(Some(&base), r#"{"entries":[],"b":1}"#);
    let same = send(Some(&base), r#"{"entries":[],"a":1}"#);
    let answers = ["accepted", "accepted", "conflict", "merged"];
    assert_eq!(
        ada.push(&[base.clone(), first, second.clone(), same]).await,
        answers
    );
    let state = State(ada.item().await);
    assert_eq!(state.content(), json!({"entries": [], "a": 1}));
    assert_eq!(
        state.conflicts(),
        json!([[null, null, [{"entries": [], "b": 1}]]])
    );

    // A deletion must not hide the open version.
    let current = state.0["revision"].clone();
    let deleted = deletion(state.successor(nothing));
    assert_eq!(ada.push(&[deleted]).await, ["conflict"]);
    let state = State(ada.item().await);
    assert_eq!(state.0["revision"], current);
    let conflict = json!([[null, null, [{"entries": [], "b": 1}, null]]]);
    assert_eq!(state.conflicts(), conflict);

    // The deletion was there first: the changed content comes back.
    let ada = Users::new().await.ada;
    let deleted = deletion(send(Some(&base), r#"{"entries":[]}"#));
    let answers = ["accepted", "accepted", "conflict"];
    assert_eq!(ada.push(&[base.clone(), deleted, second]).await, answers);
    let state = State(ada.item().await);
    assert!(!state.is_deleted());
    assert_eq!(state.content(), json!({"entries": [], "b": 1}));
    assert_eq!(state.conflicts(), json!([[null, null, [null]]]));
}

#[tokio::test]
async fn time_in_the_future_counts_as_the_time_of_the_core() {
    let trip = Trip::new().await;
    let far_future = now() + 1_000_000_000;
    let received_after = now();
    let wrong_clock = trip.stale(set_checked(A, true, far_future));
    assert_eq!(trip.push(&wrong_clock).await, "merged");
    let received_before = now();
    let state = trip.state().await;
    let checked = &state.entry("a").unwrap()["checked"];
    assert_eq!(checked["value"], true);
    let changed_at = checked["changed_at"].as_i64().unwrap();
    assert!((received_after..=received_before).contains(&changed_at));

    // The device goes on without fetching the correction: its old time does not count as a new change.
    let unrelated = successor(&wrong_clock, set_title("Rome"));
    assert_eq!(trip.push(&unrelated).await, "merged");
    let state = trip.state().await;
    assert_eq!(
        state.entry("a").unwrap()["checked"]["changed_at"],
        changed_at
    );
    let unrelated = state.successor(set_text(B, "Boots"));
    assert_eq!(trip.push(&unrelated).await, "accepted");

    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    let later = trip.stale(set_checked(A, false, changed_at + 1));
    assert_eq!(trip.push(&later).await, "merged");
    let state = trip.state().await;
    let expected = volatile(false, changed_at + 1);
    assert_eq!(state.entry("a").unwrap()["checked"], expected);
    assert_eq!(state.content()["title"], "Rome");
    assert_eq!(state.text("b"), "Boots");
}

#[tokio::test]
async fn time_in_the_future_is_corrected_in_a_new_item_and_a_new_entry() {
    let ada = Users::new().await.ada;
    let mut future = entry("a", "Socks");
    future["checked"] = volatile(true, i64::MAX);
    let content = json!({"title": "Trip", "entries": [future]});
    let first = revision(&new_id(), None, &content.to_string());
    assert_eq!(ada.push(std::slice::from_ref(&first)).await, ["merged"]);
    let state = State(ada.item().await);
    assert_eq!(state.0["revision"]["parent_id"], first["id"]);
    let is_corrected = |state: &State, id| {
        state.entry(id).unwrap()["checked"]["changed_at"]
            .as_i64()
            .unwrap()
            <= now()
    };
    assert!(is_corrected(&state, "a"));

    let mut future = future.clone();
    future["id"] = "b".into();
    let next = state.successor(|content| content["entries"].as_array_mut().unwrap().push(future));
    assert_eq!(ada.push(&[next]).await, ["merged"]);
    assert!(is_corrected(&State(ada.item().await), "b"));
}

#[tokio::test]
async fn user_chooses_a_text_or_keeps_both() {
    for (chosen, other) in [
        ("Wool socks", None),
        ("Thin socks", None),
        ("Wool socks", Some("Thin socks")),
    ] {
        let trip = trip_with_two_texts().await;
        let state = trip.state().await;
        let decision = state.resolution(&[state.version_id()], |content| {
            set_text(A, chosen)(content);
            if let Some(other) = other {
                content["entries"]
                    .as_array_mut()
                    .unwrap()
                    .push(entry("c", other));
            }
        });
        assert_eq!(trip.push(&decision).await, "accepted");
        let state = trip.state().await;
        assert_eq!(state.text("a"), chosen);
        assert_eq!(
            state.entry("c").map(|entry| entry["text"].clone()),
            other.map(Value::from)
        );
        assert_eq!(state.conflicts(), json!([]));
    }
}

async fn trip_with_two_texts() -> Trip {
    let trip = Trip::new().await;
    trip.push(&trip.stale(set_text(A, "Wool socks"))).await;
    trip.push(&trip.stale(set_text(A, "Thin socks"))).await;
    trip
}

async fn trip_with_a_deleted_entry() -> Trip {
    let trip = Trip::new().await;
    trip.push(&trip.stale(set_text(A, "Wool socks"))).await;
    trip.push(&trip.stale(remove(A))).await;
    trip
}

async fn trip_with_a_deletion() -> Trip {
    let trip = Trip::new().await;
    trip.push(&trip.stale(set_title("Rome"))).await;
    trip.push(&deletion(trip.stale(nothing))).await;
    trip
}

async fn trip_with_a_version_of_the_whole_item() -> Trip {
    let trip = Trip::new().await;
    trip.push(&trip.stale(set_title("Rome"))).await;
    trip.push(&with(
        trip.stale(set_title("Paris")),
        "encoding",
        "sealed/9",
    ))
    .await;
    trip
}

#[tokio::test]
async fn user_keeps_or_deletes_what_another_device_deleted() {
    let trip = trip_with_a_deleted_entry().await;
    let version = trip.state().await.version_id().to_owned();
    assert_eq!(trip.resolve(&[&version], nothing).await, "accepted");
    let state = trip.state().await;
    assert_eq!(
        (state.text("a"), state.conflicts()),
        ("Wool socks".into(), json!([]))
    );

    let trip = trip_with_a_deleted_entry().await;
    let version = trip.state().await.version_id().to_owned();
    assert_eq!(trip.resolve(&[&version], remove(A)).await, "accepted");
    let state = trip.state().await;
    assert_eq!((state.entry("a"), state.conflicts()), (None, json!([])));

    for is_deleted in [false, true] {
        let trip = trip_with_a_deletion().await;
        let state = trip.state().await;
        let decision = state.resolution(&[state.version_id()], nothing);
        let decision = with(decision, "deleted", is_deleted);
        assert_eq!(trip.push(&decision).await, "accepted");
        let state = trip.state().await;
        assert_eq!(
            (state.is_deleted(), state.conflicts()),
            (is_deleted, json!([]))
        );
    }
}

#[tokio::test]
async fn item_restored_after_a_decision_keeps_what_the_other_device_did_not_have() {
    let trip = trip_with_a_deletion().await;
    let state = trip.state().await;
    trip.push(&state.successor(set_text(A, "Wool socks"))).await;
    let newer = trip.state().await;
    let delete = deletion(newer.resolution(&[newer.version_id()], nothing));
    assert_eq!(trip.push(&delete).await, "accepted");
    // This device does not know the new text.
    let keep = state.resolution(&[state.version_id()], nothing);
    assert_eq!(trip.push(&keep).await, "conflict");
    assert_eq!(trip.state().await.text("a"), "Wool socks");

    // The same with a content that the Core cannot merge. Then the deletion has nothing in common with the new state.
    let trip = Trip::new().await;
    let current = trip.stale(set_text(A, "Wool socks"));
    trip.push(&current).await;
    let sealed = with(trip.stale(nothing), "encoding", "sealed/9");
    trip.push(&sealed).await;
    let state = trip.state().await;
    let delete = deletion(state.resolution(&[state.version_id()], nothing));
    assert_eq!(trip.push(&delete).await, "accepted");
    let next = with(
        trip.stale(set_title("Rome")),
        "parent_id",
        sealed["id"].clone(),
    );
    assert_eq!(trip.push(&next).await, "conflict");
    assert_eq!(trip.state().await.content()["title"], "Rome");
    let restored = with(successor(&delete, nothing), "deleted", false);
    assert_eq!(trip.push(&restored).await, "conflict");
    let state = trip.state().await;
    assert_eq!(
        state.0["conflicts"][0]["versions"][0]["content"],
        restored["content"]
    );
}

/// The device already deleted the Item before the User decides, so compared with its parent nothing changes.
#[tokio::test]
async fn decision_for_the_own_deletion_is_not_lost() {
    let trip = trip_with_a_deletion().await;
    let state = trip.state().await;
    let own_deletion = deletion(state.successor(nothing));
    assert_eq!(trip.push(&own_deletion).await, "conflict");
    let decision = successor(&own_deletion, nothing);
    let decision = with(decision, "resolves", json!([state.version_id()]));
    assert_eq!(trip.push(&decision).await, "merged");
    let state = trip.state().await;
    assert!(state.is_deleted());
    assert_eq!(state.conflicts(), json!([]));
}

#[tokio::test]
async fn user_chooses_a_version_of_the_whole_item() {
    for title in ["Rome", "Paris"] {
        let trip = trip_with_a_version_of_the_whole_item().await;
        let state = trip.state().await;
        let decision = state.resolution(&[state.version_id()], set_title(title));
        // Another device goes on meanwhile.
        trip.push(&state.successor(set_text(B, "Boots"))).await;
        assert_eq!(trip.push(&decision).await, "merged");
        let state = trip.state().await;
        assert_eq!(
            (state.content()["title"].clone(), state.text("b")),
            (title.into(), "Boots".into())
        );
        assert_eq!(state.conflicts(), json!([]));
    }
}

#[tokio::test]
async fn third_device_adds_its_version_to_the_open_conflict() {
    let trip = trip_with_two_texts().await;
    assert_eq!(
        trip.push(&trip.stale(set_text(A, "No socks"))).await,
        "conflict"
    );
    // Not twice
    assert_eq!(
        trip.push(&trip.stale(set_text(A, "No socks"))).await,
        "conflict"
    );
    let state = trip.state().await;
    assert_eq!(state.text("a"), "Wool socks");
    assert_eq!(
        state.conflicts(),
        json!([["a", "text", ["Thin socks", "No socks"]]])
    );
}

#[tokio::test]
async fn version_that_the_user_did_not_see_stays_open() {
    let trip = trip_with_two_texts().await;
    let seen = trip.state().await;
    let decision = seen.resolution(&[seen.version_id()], set_text(A, "Thin socks"));
    trip.push(&trip.stale(set_text(A, "No socks"))).await;
    trip.push(&decision).await;
    let state = trip.state().await;
    assert_eq!(state.text("a"), "Thin socks");
    assert_eq!(state.conflicts(), json!([["a", "text", ["No socks"]]]));
}

#[tokio::test]
async fn item_with_too_large_conflicts_takes_no_further_version_until_the_user_decides() {
    let trip = Trip::new().await;
    trip.push(&trip.stale(set_title("Rome"))).await;
    let large = || {
        let content = "a".repeat(MAXIMUM_CONTENT_BYTES - 36) + &new_id();
        let item_id = trip.base["item_id"].as_str().unwrap();
        revision(item_id, Some(&trip.base), &content)
    };
    for _ in 0..7 {
        assert_eq!(trip.push(&large()).await, "conflict");
    }
    let rejected = large();
    assert_eq!(trip.push(&rejected).await, "too_many_conflicts");
    let state = trip.state().await;
    let versions = state.0["conflicts"][0]["versions"].as_array().unwrap();
    assert_eq!(versions.len(), 7);

    // What opens no Conflict is still possible, a decision too.
    assert_eq!(trip.resolve(&[], set_title("Paris")).await, "accepted");
    let decided = versions[0]["id"].as_str().unwrap();
    assert_eq!(trip.resolve(&[decided], nothing).await, "accepted");
    assert_eq!(trip.push(&rejected).await, "conflict");
}

#[tokio::test]
async fn different_decisions_on_two_devices_are_a_new_conflict() {
    let kept = "Wool socks";
    let other = "Thin socks";
    for (first, second) in [(kept, other), (other, kept)] {
        let trip = trip_with_two_texts().await;
        let state = trip.state().await;
        let decision = |text| state.resolution(&[state.version_id()], set_text(A, text));
        assert_eq!(trip.push(&decision(first)).await, "accepted");
        assert_eq!(
            trip.push(&decision(first)).await,
            "merged",
            "the same decision"
        );
        assert_eq!(trip.state().await.conflicts(), json!([]));
        assert_eq!(trip.push(&decision(second)).await, "conflict");
        let state = trip.state().await;
        assert_eq!(state.text("a"), first);
        assert_eq!(state.conflicts(), json!([["a", "text", [second]]]));
    }

    for is_kept_first in [false, true] {
        let trip = trip_with_a_deleted_entry().await;
        let state = trip.state().await;
        let keep = state.resolution(&[state.version_id()], nothing);
        let delete = state.resolution(&[state.version_id()], remove(A));
        let [first, second] = if is_kept_first {
            [keep, delete]
        } else {
            [delete, keep]
        };
        assert_eq!(trip.push(&first).await, "accepted");
        assert_eq!(trip.push(&second).await, "conflict");
        let state = trip.state().await;
        assert_eq!(state.text("a"), "Wool socks");
        assert_eq!(state.conflicts(), json!([["a", null, [null]]]));

        let trip = trip_with_a_deletion().await;
        let state = trip.state().await;
        let keep = state.resolution(&[state.version_id()], nothing);
        let delete = deletion(state.resolution(&[state.version_id()], nothing));
        let [first, second] = if is_kept_first {
            [keep, delete]
        } else {
            [delete, keep]
        };
        assert_eq!(trip.push(&first).await, "accepted");
        assert_eq!(trip.push(&second).await, "conflict");
        let state = trip.state().await;
        assert!(!state.is_deleted());
        assert_eq!(state.conflicts(), json!([[null, null, [null]]]));
    }

    for (first, second) in [("Rome", "Paris"), ("Paris", "Rome")] {
        let trip = trip_with_a_version_of_the_whole_item().await;
        let state = trip.state().await;
        let decision = |title| state.resolution(&[state.version_id()], set_title(title));
        assert_eq!(trip.push(&decision(first)).await, "accepted");
        assert_eq!(trip.push(&decision(second)).await, "conflict");
        let state = trip.state().await;
        assert_eq!(state.content()["title"], first);
        assert_eq!(state.0["conflicts"][0]["field"], Value::Null);
        assert_eq!(state.conflicts()[0][2][0]["title"], second);
    }
}

/// Otherwise the User would no longer see the open version.
#[tokio::test]
async fn deletion_does_not_hide_an_open_conflict() {
    let trip = trip_with_two_texts().await;
    let state = trip.state().await;
    assert_eq!(trip.push(&state.successor(remove(A))).await, "conflict");
    let state = trip.state().await;
    assert_eq!(state.text("a"), "Wool socks");
    let open = json!([["a", "text", ["Thin socks"]], ["a", null, [null]]]);
    assert_eq!(state.conflicts(), open);

    let state = trip.state().await;
    assert_eq!(
        trip.push(&deletion(state.successor(nothing))).await,
        "conflict"
    );
    let state = trip.state().await;
    assert!(!state.is_deleted());
    assert_eq!(state.conflicts().as_array().unwrap().len(), 3);
}

#[tokio::test]
async fn successor_replaces_the_version_of_its_parent() {
    let trip = trip_with_two_texts().await;
    let mine = trip.stale(set_text(A, "Red socks"));
    trip.push(&mine).await;
    // The device goes on without fetching, first somewhere else.
    let elsewhere = successor(&mine, set_title("Rome"));
    assert_eq!(trip.push(&elsewhere).await, "merged");
    let open = json!([["a", "text", ["Thin socks", "Red socks"]]]);
    assert_eq!(trip.state().await.conflicts(), open);
    let again = successor(&elsewhere, set_text(A, "Blue socks"));
    assert_eq!(trip.push(&again).await, "conflict");
    let open = json!([["a", "text", ["Thin socks", "Blue socks"]]]);
    assert_eq!(trip.state().await.conflicts(), open);
    let gone = successor(&again, remove(A));
    assert_eq!(trip.push(&gone).await, "conflict");
    let open = json!([["a", "text", ["Thin socks"]], ["a", null, [null]]]);
    assert_eq!(trip.state().await.conflicts(), open);
    // Undone, and now the same text as in the Core.
    let back = trip.stale(set_text(A, "Wool socks"));
    let back = with(back, "parent_id", gone["id"].clone());
    trip.push(&back).await;
    let state = trip.state().await;
    assert_eq!(state.conflicts(), json!([["a", "text", ["Thin socks"]]]));
}

/// Compared with its parent, the restored Item has no change of its own.
#[tokio::test]
async fn successor_does_not_replace_the_same_version_of_another_device() {
    let trip = Trip::new().await;
    trip.push(&trip.stale(set_text(0, "Y"))).await;
    let [one, other] = [(); 2].map(|()| trip.stale(set_text(0, "X")));
    assert_eq!(trip.push(&one).await, "conflict");
    assert_eq!(trip.push(&other).await, "conflict");
    let state = trip.state().await;
    assert_eq!(state.conflicts(), json!([["a", "text", ["X"]]]));

    let next = successor(&one, set_text(0, "X2"));
    assert_eq!(trip.push(&next).await, "conflict");
    let conflicts = trip.state().await.conflicts();
    assert_eq!(conflicts, json!([["a", "text", ["X", "X2"]]]));

    // One decision is enough for both devices with the same version.
    trip.push(&successor(&next, set_text(0, "X"))).await;
    let state = trip.state().await;
    assert_eq!(state.conflicts(), json!([["a", "text", ["X"]]]));
    trip.resolve(&[state.version_id()], nothing).await;
    assert_eq!(trip.state().await.conflicts(), json!([]));
}

#[tokio::test]
async fn changes_before_a_deletion_come_back_with_the_item() {
    let trip = trip_with_a_deletion().await;
    let state = trip.state().await;
    let versions = [state.version_id()];
    trip.push(&state.resolution(&versions, nothing)).await;
    let other_deletion = deletion(state.resolution(&versions, nothing));
    assert_eq!(trip.push(&other_deletion).await, "conflict");
    let with_entry = deletion(state.resolution(&versions, |content| {
        content["entries"]
            .as_array_mut()
            .unwrap()
            .push(entry("c", "Hat"));
    }));
    assert_eq!(trip.push(&with_entry).await, "conflict");
    let restored = with(successor(&with_entry, nothing), "deleted", false);
    assert_eq!(trip.push(&restored).await, "merged");
    assert_eq!(trip.state().await.text("c"), "Hat");

    // The titles differ, so the Core did not merge the second deletion.
    let trip = Trip::new().await;
    trip.push(&deletion(trip.stale(set_title("Rome")))).await;
    let other_deletion = deletion(trip.stale(set_title("Paris")));
    assert_eq!(trip.push(&other_deletion).await, "merged");
    let state = trip.state().await;
    assert!(state.is_deleted());
    assert_eq!(state.conflicts(), json!([]));
    let restored = with(successor(&other_deletion, nothing), "deleted", false);
    assert_eq!(trip.push(&restored).await, "conflict");
    let state = trip.state().await;
    assert_eq!(state.content()["title"], "Paris");
    assert_eq!(state.conflicts(), json!([[null, null, [null]]]));
}

#[tokio::test]
async fn version_that_the_item_shows_is_no_longer_open() {
    let trip = trip_with_two_texts().await;
    let state = trip.state().await;
    let change = state.successor(set_text(A, "Thin socks"));
    assert_eq!(trip.push(&change).await, "accepted");
    assert_eq!(trip.state().await.conflicts(), json!([]));
}

#[tokio::test]
async fn versions_of_another_item_or_user_cannot_be_resolved() {
    let trip = trip_with_two_texts().await;
    let before = trip.state().await;
    let version = before.version_id();
    let foreign = revision(&new_id(), None, "{}");
    let foreign = with(foreign, "resolves", json!([version, new_id()]));
    assert_eq!(
        trip.users.bob.push(std::slice::from_ref(&foreign)).await,
        ["accepted"]
    );
    let other_item = with(foreign, "item_id", new_id());
    let other_item = with(other_item, "id", new_id());
    assert_eq!(trip.push(&other_item).await, "accepted");
    let changes = trip.device().changes(0).await;
    assert_eq!(changes["items"][0], before.0);
}

#[tokio::test]
async fn answer_to_a_repeated_revision_stays_the_same() {
    let trip = Trip::new().await;
    trip.push(&trip.stale(set_text(A, "Wool socks"))).await;
    let merged = trip.stale(set_title("Rome"));
    let conflict = trip.stale(set_text(A, "Thin socks"));
    let sent = [trip.base.clone(), merged, conflict];
    assert_eq!(trip.device().push(&sent[1..]).await, ["merged", "conflict"]);
    let state = trip.state().await;
    trip.resolve(&[state.version_id()], nothing).await;
    let before = trip.state().await;
    assert_eq!(
        trip.device().push(&sent).await,
        ["accepted", "merged", "conflict"]
    );
    assert_eq!(trip.state().await.0, before.0);

    let of_core = with(trip.stale(nothing), "id", state.0["revision"]["id"].clone());
    assert_eq!(trip.push(&of_core).await, "id_taken");
}

#[tokio::test]
async fn unknown_fields_and_numbers_survive_a_merge() {
    let ada = Users::new().await.ada;
    let mut unknown = entry("a", "Socks");
    unknown["amount"] = json!({"value": 0.30000000000000004, "unit": "kg"});
    let content = json!({"title": "Trip", "icon": 9007199254740993_i64, "entries": [unknown]});
    let base = revision(&new_id(), None, &content.to_string());
    let first = successor(&base, |content| {
        content["entries"][A]["color"] = "red".into()
    });
    let second = successor(&base, |content| content["tags"] = json!([1, null, 1e300]));
    let third = successor(&base, |content| {
        content["entries"][A]["color"] = "blue".into()
    });
    let answers = ["accepted", "accepted", "merged", "conflict"];
    assert_eq!(ada.push(&[base, first, second, third]).await, answers);

    let state = State(ada.item().await);
    unknown["color"] = "red".into();
    let expected = json!({"title": "Trip", "icon": 9007199254740993_i64, "tags": [1, null, 1e300], "entries": [unknown]});
    assert_eq!(state.content(), expected);
    assert_eq!(state.conflicts(), json!([["a", "color", ["blue"]]]));
}
