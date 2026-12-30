//! Devices that change one Checklist at random and exchange it at random times lose no change.
//!
//! Every text and every time is used only once, so the test finds each change again by its value and needs nothing of
//! the merge itself.

use std::collections::{HashMap, HashSet};

use rand::rngs::StdRng;
use rand::seq::IndexedRandom;
use rand::{RngExt, SeedableRng};
use serde_json::{Value, json};

use crate::sync::{Device, Users, new_id, revision, with};

const ITEMS: u64 = 30;
const DEVICES: usize = 4;
const STEPS: usize = 150;
/// Stands for the Item where otherwise the ID of an entry is.
const ITEM: &str = "item";

/// What the User did in one Revision, for the test.
#[derive(Clone, Default)]
struct Changes {
    written: Vec<String>,
    /// Texts, times and deleted entries that the User saw and replaced, deleted or did not choose.
    given_up: Vec<String>,
    /// Texts that the User chose.
    chosen: Vec<String>,
    /// What came back when the User restored the Item.
    restored: Vec<String>,
    /// Volatile Field and time.
    volatile: Vec<(String, i64)>,
    deleted: Vec<String>,
    kept: Vec<String>,
    /// Entries of versions of the whole Item that the User did not choose.
    discarded: Vec<String>,
}

#[derive(Default)]
struct SimulatedDevice {
    number: usize,
    /// The Revision on which the next one follows.
    parent: Option<Value>,
    content: Value,
    is_deleted: bool,
    conflicts: Vec<Value>,
    resolves: Vec<Value>,
    changes: Option<Changes>,
    /// Entries that this device deleted since it fetched the Item.
    deleted_entries: Vec<String>,
    outbox: Vec<(Value, Changes)>,
}

/// All changes that the Core received.
#[derive(Default)]
struct Received {
    written: HashSet<String>,
    /// With the numbers of the devices.
    given_up: HashMap<String, HashSet<usize>>,
    volatile: HashMap<String, Vec<i64>>,
    /// Those that nobody took back.
    deleted: HashSet<String>,
    ever_deleted: HashSet<String>,
}

struct Simulation {
    random: StdRng,
    core: Device,
    /// The last change before those of this Item.
    since: i64,
    item_id: String,
    counter: i64,
    received: Received,
    outcomes: HashMap<String, usize>,
}

/// All texts and numbers, among them the marks of the changes.
fn marks(value: &Value) -> Vec<String> {
    match value {
        Value::Array(values) => values.iter().flat_map(marks).collect(),
        Value::Object(fields) => fields.values().flat_map(marks).collect(),
        Value::String(text) => vec![text.clone()],
        Value::Number(number) => vec![number.to_string()],
        _ => Vec::new(),
    }
}

fn entries(content: &Value) -> &Vec<Value> {
    content["entries"].as_array().unwrap()
}

fn entry_ids(content: &Value) -> Vec<String> {
    let ids = entries(content)
        .iter()
        .map(|entry| entry["id"].as_str().unwrap());
    ids.map(str::to_owned).collect()
}

/// `None` for a deletion.
fn version_content(version: &Value) -> Option<Value> {
    let content = version["content"].as_str()?;
    Some(serde_json::from_str(content).unwrap())
}

impl SimulatedDevice {
    fn index_of(&self, entry_id: &Value) -> Option<usize> {
        entries(&self.content)
            .iter()
            .position(|entry| entry["id"] == *entry_id)
    }

    fn changes(&mut self) -> &mut Changes {
        self.changes.get_or_insert_default()
    }

    fn set_field(&mut self, index: Option<usize>, field: &str, text: Value) {
        let place = match index {
            Some(index) => &mut self.content["entries"][index][field],
            None => &mut self.content[field],
        };
        let before = std::mem::replace(place, text);
        self.changes().given_up.extend(marks(&before));
    }

    fn delete_entry(&mut self, index: usize) {
        self.deleted_entries
            .push(entry_ids(&self.content)[index].clone());
        let entry = self.content["entries"]
            .as_array_mut()
            .unwrap()
            .remove(index);
        let changes = self.changes();
        changes.given_up.extend(marks(&entry));
        changes
            .deleted
            .push(entry["id"].as_str().unwrap().to_owned());
    }

    fn delete_item(&mut self) {
        self.is_deleted = true;
        // The deletion of the Item stands for everything that the device did to it before.
        let deleted_entries = self.deleted_entries.clone();
        self.changes().given_up.extend(deleted_entries);
        let content = marks(&self.content);
        let changes = self.changes();
        changes.given_up.extend(content);
        changes.deleted.push(ITEM.to_owned());
    }

    fn keep(&mut self, id: &str) {
        let changes = self.changes();
        changes.deleted.retain(|deleted| deleted != id);
        changes.kept.push(id.to_owned());
    }

    /// The changes since the last Revision become the next one.
    fn finish_revision(&mut self, item_id: &str) {
        let Some(changes) = self.changes.take() else {
            return;
        };
        let next = revision(item_id, self.parent.as_ref(), &self.content.to_string());
        let next = with(next, "deleted", self.is_deleted);
        let next = with(next, "resolves", std::mem::take(&mut self.resolves));
        self.parent = Some(next.clone());
        self.outbox.push((next, changes));
    }
}

impl Received {
    fn is_given_up(&self, mark: &str) -> bool {
        self.given_up
            .get(mark)
            .is_some_and(|devices| !devices.is_empty())
    }

    fn add(&mut self, device: usize, changes: Changes) {
        self.written.extend(changes.written);
        for chosen in &changes.chosen {
            self.given_up.remove(chosen);
        }
        for restored in &changes.restored {
            if let Some(devices) = self.given_up.get_mut(restored) {
                devices.remove(&device);
            }
        }
        for mark in changes.given_up {
            self.given_up.entry(mark).or_default().insert(device);
        }
        for (field, changed_at) in changes.volatile {
            self.volatile.entry(field).or_default().push(changed_at);
        }
        for kept in &changes.kept {
            self.deleted.remove(kept);
        }
        self.ever_deleted.extend(changes.deleted.iter().cloned());
        self.ever_deleted.extend(changes.discarded);
        self.deleted.extend(changes.deleted);
    }

    /// Every change is in the Item, in an open Conflict, or a User who saw it gave it up.
    fn check(&self, item: &Value) {
        let content: Value =
            serde_json::from_str(item["revision"]["content"].as_str().unwrap()).unwrap();
        let conflicts = item["conflicts"].as_array().unwrap();
        let is_deleted = item["revision"]["deleted"] == true;
        assert!(!is_deleted || conflicts.is_empty(), "hidden Conflict");

        let mut found: HashSet<String> = HashSet::new();
        if !is_deleted {
            found.extend(marks(&content));
        }
        let mut open_deletions = HashSet::new();
        let mut open_contents = Vec::new();
        for conflict in conflicts {
            let entry_id = &conflict["entry_id"];
            let is_shown = entries(&content)
                .iter()
                .any(|entry| entry["id"] == *entry_id);
            assert!(entry_id.is_null() || is_shown, "hidden Conflict");
            for version in conflict["versions"].as_array().unwrap() {
                match version_content(version) {
                    Some(value) => {
                        found.extend(marks(&value));
                        if conflict["entry_id"].is_null() && conflict["field"].is_null() {
                            open_contents.push(entry_ids(&value));
                        }
                    }
                    None => {
                        open_deletions.insert(conflict["entry_id"].as_str().unwrap_or(ITEM));
                    }
                }
            }
        }
        for text in &self.written {
            let is_kept = found.contains(text) || self.is_given_up(text);
            assert!(is_kept, "lost text {text}");
        }

        // A deleted Item still has its check marks. They count again when the User restores it.
        found.extend(marks(&content));
        for (field, times) in &self.volatile {
            let latest = times.iter().max().unwrap().to_string();
            let entry_id = field.split(' ').next().unwrap();
            let is_kept = found.contains(&latest)
                || self.is_given_up(&latest)
                || self.ever_deleted.contains(entry_id);
            assert!(is_kept, "lost {field} of {latest}");
        }

        let shown = entry_ids(&content);
        for id in &self.deleted {
            let is_shown = !is_deleted && (id == ITEM || shown.contains(id));
            let is_open = open_deletions.contains(id.as_str())
                || open_contents
                    .iter()
                    .any(|entry_ids| !entry_ids.contains(id));
            let is_kept = !is_shown || is_open || self.is_given_up(id);
            assert!(is_kept, "lost deletion of {id}");
        }
    }
}

impl Simulation {
    fn next_number(&mut self) -> i64 {
        self.counter += 1;
        self.counter
    }

    fn new_text(&mut self, device: &mut SimulatedDevice) -> Value {
        let text = format!("text {}", self.next_number());
        device.changes().written.push(text.clone());
        text.into()
    }

    fn new_volatile(&mut self, device: &mut SimulatedDevice, entry_id: &str, field: &str) -> Value {
        let changed_at = self.next_number();
        let volatile = (format!("{entry_id} {field}"), changed_at);
        device.changes().volatile.push(volatile);
        json!({"value": self.random.random::<bool>(), "changed_at": changed_at})
    }

    fn add_entry(&mut self, device: &mut SimulatedDevice, text: Value) {
        let id = format!("entry-{}", self.next_number());
        let entry = json!({
            "id": id, "text": text, "checked": self.new_volatile(device, &id, "checked"),
            "position": self.new_volatile(device, &id, "position"),
        });
        device.content["entries"]
            .as_array_mut()
            .unwrap()
            .push(entry);
    }

    fn edit(&mut self, device: &mut SimulatedDevice) {
        if device.is_deleted {
            device.is_deleted = false;
            let mut restored = marks(&device.content);
            restored.extend(device.deleted_entries.clone());
            let changes = device.changes();
            changes.given_up.retain(|mark| !restored.contains(mark));
            changes.restored.extend(restored);
            device.keep(ITEM);
            return;
        }
        let entry_count = entries(&device.content).len();
        let index = (entry_count > 0).then(|| self.random.random_range(0..entry_count));
        match (self.random.random_range(0..100), index) {
            (0..15, _) => {
                let title = self.new_text(device);
                device.set_field(None, "title", title);
            }
            (15..18, _) => device.delete_item(),
            (18..50, Some(index)) => {
                let text = self.new_text(device);
                device.set_field(Some(index), "text", text);
            }
            (50..58, Some(index)) => {
                let note = self.new_text(device);
                device.set_field(Some(index), "unknown", note);
            }
            (58..76, Some(index)) => {
                let field = *["checked", "position"].choose(&mut self.random).unwrap();
                let id = device.content["entries"][index]["id"]
                    .as_str()
                    .unwrap()
                    .to_owned();
                let volatile = self.new_volatile(device, &id, field);
                device.set_field(Some(index), field, volatile);
            }
            (76..88, Some(index)) => device.delete_entry(index),
            _ => {
                let text = self.new_text(device);
                self.add_entry(device, text);
            }
        }
    }

    /// The User decides on one Conflict that the device knows.
    fn resolve(&mut self, device: &mut SimulatedDevice) {
        if device.is_deleted || device.conflicts.is_empty() {
            return;
        }
        let conflict = device
            .conflicts
            .swap_remove(self.random.random_range(0..device.conflicts.len()));
        let (entry_id, field) = (&conflict["entry_id"], &conflict["field"]);
        let index = device.index_of(entry_id);
        if !entry_id.is_null() && index.is_none() {
            return; // deleted meanwhile, on this device
        }
        let versions = conflict["versions"].as_array().unwrap();
        device
            .resolves
            .extend(versions.iter().map(|version| version["id"].clone()));
        // Without a choice: what the Item shows.
        let choice = self.random.random_range(0..=versions.len());
        let choice = versions.get(choice).map(version_content);
        let others = versions.iter().filter_map(version_content);
        let others = others.filter(|other| choice.as_ref() != Some(&Some(other.clone())));
        let others: Vec<Value> = others.collect();
        if entry_id.is_null() && field.is_null() {
            let discarded = others.iter().flat_map(entry_ids);
            device.changes().discarded.extend(discarded);
        }
        device
            .changes()
            .given_up
            .extend(others.iter().flat_map(marks));

        if let Some(field) = field.as_str() {
            let shown = match index {
                Some(index) => device.content["entries"][index][field].clone(),
                None => device.content[field].clone(),
            };
            let is_both = field == "text" && self.random.random_bool(0.3);
            let chosen = match choice {
                Some(Some(chosen)) if is_both => {
                    device.changes().chosen.extend(marks(&chosen));
                    self.add_entry(device, chosen);
                    shown
                }
                Some(Some(chosen)) => {
                    device.set_field(index, field, chosen.clone());
                    chosen
                }
                _ => shown,
            };
            device.changes().chosen.extend(marks(&chosen));
            return;
        }
        match (choice, index) {
            (Some(None), Some(index)) => device.delete_entry(index),
            (Some(None), None) => {
                // The User does not choose the versions in which an entry is missing.
                for id in entry_ids(&device.content) {
                    device.keep(&id);
                }
                device.delete_item();
            }
            (None, Some(_)) => device.keep(entry_id.as_str().unwrap()),
            (choice, _) => {
                if let Some(Some(chosen)) = choice {
                    let before = std::mem::replace(&mut device.content, chosen);
                    let after = entry_ids(&device.content);
                    let gone = entry_ids(&before)
                        .into_iter()
                        .filter(|id| !after.contains(id));
                    let changes = device.changes();
                    changes.given_up.extend(marks(&before));
                    changes.deleted.extend(gone);
                }
                device.keep(ITEM);
                for id in entry_ids(&device.content) {
                    device.keep(&id);
                }
            }
        }
    }

    async fn item(&self) -> Value {
        let changes = self.core.changes(self.since).await;
        assert_eq!(changes["items"].as_array().unwrap().len(), 1);
        changes["items"][0].clone()
    }

    async fn send(&mut self, device: &mut SimulatedDevice) {
        device.finish_revision(&self.item_id);
        if device.outbox.is_empty() {
            return;
        }
        let (revisions, changes): (Vec<_>, Vec<_>) = device.outbox.drain(..).unzip();
        let outcomes = self.core.push(&revisions).await;
        changes
            .into_iter()
            .for_each(|changes| self.received.add(device.number, changes));
        let item = self.item().await;
        self.received.check(&item);
        if self.random.random_bool(0.1) {
            assert_eq!(self.core.push(&revisions).await, outcomes);
            assert_eq!(self.item().await, item);
        }
        for outcome in outcomes {
            *self.outcomes.entry(outcome).or_default() += 1;
        }
    }

    async fn fetch(&mut self, device: &mut SimulatedDevice) {
        self.send(device).await;
        let item = self.item().await;
        let revision = &item["revision"];
        *device = SimulatedDevice {
            number: device.number,
            content: serde_json::from_str(revision["content"].as_str().unwrap()).unwrap(),
            is_deleted: revision["deleted"] == true,
            conflicts: item["conflicts"].as_array().unwrap().clone(),
            parent: Some(revision.clone()),
            ..SimulatedDevice::default()
        };
    }

    async fn run(&mut self) {
        let mut devices: [SimulatedDevice; DEVICES] = Default::default();
        for (number, device) in devices.iter_mut().enumerate() {
            device.number = number;
        }
        let [first, others @ ..] = &mut devices;
        first.content = json!({"title": "", "entries": []});
        for _ in 0..3 {
            let text = self.new_text(first);
            self.add_entry(first, text);
        }
        self.send(first).await;
        for device in others {
            self.fetch(device).await;
        }
        for _ in 0..STEPS {
            let device = &mut devices[self.random.random_range(0..DEVICES)];
            match self.random.random_range(0..100) {
                0..60 => self.edit(device),
                60..75 => self.resolve(device),
                75..82 => device.finish_revision(&self.item_id),
                82..88 => self.send(device).await,
                _ => self.fetch(device).await,
            }
        }
        for device in &mut devices {
            self.send(device).await;
        }
        let [device, ..] = &mut devices;
        self.fetch(device).await;
        while !device.conflicts.is_empty() {
            while !device.is_deleted && !device.conflicts.is_empty() {
                self.resolve(device);
            }
            self.fetch(device).await;
        }
    }
}

#[tokio::test]
async fn no_change_is_lost() {
    let users = Users::new().await;
    let mut outcomes = HashMap::new();
    let mut since = 0;
    for seed in 0..ITEMS {
        println!("seed {seed} {outcomes:?}"); // the last one is the one that failed
        let mut simulation = Simulation {
            random: StdRng::seed_from_u64(seed),
            since,
            core: users.ada.clone(),
            item_id: new_id(),
            counter: 1_000_000,
            received: Received::default(),
            outcomes,
        };
        simulation.run().await;
        outcomes = simulation.outcomes;
        since = users.ada.changes(since).await["last_change"]
            .as_i64()
            .unwrap();
    }
    for outcome in ["accepted", "merged", "conflict"] {
        assert!(outcomes[outcome] > 100, "{outcomes:?}");
    }
}
