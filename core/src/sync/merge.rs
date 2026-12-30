//! Merges the state that a device sends into the current state of an Item (ADR 0002). Pure and the same for every
//! Module: a Module only names its list field and its Volatile Fields.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use serde_json::{Map, Value};
use sqlx::FromRow;

use super::{MAXIMUM_CONTENT_BYTES, MAXIMUM_IDENTIFIER_LENGTH};

/// The only encoding that the Core reads.
const READABLE_ENCODING: &str = "json";

/// What a Module declares about its content.
pub struct ContentRules {
    /// The field with the entries. Each one is an object with an `id`.
    list_field: &'static str,
    /// Fields of an entry. Each one is an object with `value` and `changed_at`.
    volatile_fields: &'static [&'static str],
}

const CHECKLIST: ContentRules = ContentRules {
    list_field: "entries",
    volatile_fields: &["checked", "position"],
};

impl ContentRules {
    pub fn of(module: &str, item_type: &str) -> Option<&'static Self> {
        (module == "checklists" && item_type == "checklist").then_some(&CHECKLIST)
    }

    /// `None` if the content does not have the shape that a merge needs.
    pub fn read(&self, encoded: EncodedState<'_>) -> Option<State> {
        if encoded.encoding != READABLE_ENCODING {
            return None;
        }
        let mut fields: Map<String, Value> = serde_json::from_str(encoded.content).ok()?;
        let Value::Array(list) = fields.remove(self.list_field)? else {
            return None;
        };
        let mut entries = BTreeMap::new();
        for entry in list {
            let Value::Object(entry) = entry else {
                return None;
            };
            let id = entry.get("id")?.as_str()?.to_owned();
            let is_readable = self
                .volatile_fields
                .iter()
                .filter_map(|name| entry.get(*name))
                .all(|field| field.get("value").is_some() && changed_at(field).is_some());
            if !is_readable || entries.insert(id, entry).is_some() {
                return None;
            }
        }
        // Every Conflict version stores the names of its place. Postgres refuses the character.
        let is_storable =
            |name: &String| name.len() <= MAXIMUM_IDENTIFIER_LENGTH && !name.contains('\0');
        let names = entries
            .iter()
            .flat_map(|(id, entry)| entry.keys().chain([id]));
        if !fields.keys().chain(names).all(is_storable) {
            return None;
        }
        Some(State {
            fields,
            entries,
            deleted: encoded.deleted,
        })
    }

    fn same_entry(&self, one: &Map<String, Value>, other: &Map<String, Value>) -> bool {
        let lasting = |entry: &Map<String, Value>| -> BTreeMap<String, Value> {
            let fields = entry.clone().into_iter();
            fields.filter(|(name, _)| !self.is_volatile(name)).collect()
        };
        lasting(one) == lasting(other)
    }

    /// Apart from Volatile Fields.
    fn same_content(&self, one: &State, other: &State) -> bool {
        one.fields == other.fields
            && one.entries.len() == other.entries.len()
            && one.entries.iter().all(|(id, entry)| {
                let other = other.entries.get(id);
                other.is_some_and(|other| self.same_entry(entry, other))
            })
    }

    fn is_volatile(&self, name: &str) -> bool {
        self.volatile_fields.contains(&name)
    }

    fn entry_on_time(&self, entry: &Map<String, Value>, received_at: i64) -> Map<String, Value> {
        let mut entry = entry.clone();
        for name in self.volatile_fields {
            if let Some(field) = entry.get_mut(*name) {
                *field = on_time(field, received_at);
            }
        }
        entry
    }
}

/// A device with a wrong clock must not win against later changes.
fn on_time(volatile_field: &Value, received_at: i64) -> Value {
    let mut volatile_field = volatile_field.clone();
    if changed_at(&volatile_field) > Some(received_at) {
        volatile_field["changed_at"] = received_at.into();
    }
    volatile_field
}

/// Milliseconds since the epoch.
fn changed_at(volatile_field: &Value) -> Option<i64> {
    volatile_field.get("changed_at")?.as_i64()
}

/// A state as it is stored.
#[derive(Clone, Copy, PartialEq)]
pub struct EncodedState<'a> {
    pub encoding: &'a str,
    pub content: &'a str,
    pub deleted: bool,
}

/// A state that the Core can read. The order of the entries means nothing: each one carries its position.
#[derive(PartialEq)]
pub struct State {
    /// Without the list.
    fields: Map<String, Value>,
    entries: BTreeMap<String, Map<String, Value>>,
    deleted: bool,
}

impl State {
    /// `None` if there is nothing at the place.
    pub fn content_at(&self, place: &Place) -> Option<String> {
        let value = match (&place.entry_id, &place.field) {
            (None, None) => return None,
            (None, Some(field)) => self.fields.get(field)?.to_string(),
            (Some(entry_id), None) => {
                Value::Object(self.entries.get(entry_id)?.clone()).to_string()
            }
            (Some(entry_id), Some(field)) => self.entries.get(entry_id)?.get(field)?.to_string(),
        };
        Some(value)
    }

    fn into_content(self, rules: &ContentRules) -> String {
        let mut fields = self.fields;
        let entries = self.entries.into_values().map(Value::Object).collect();
        fields.insert(rules.list_field.to_owned(), Value::Array(entries));
        Value::Object(fields).to_string()
    }
}

/// Where versions differ; without both the whole Item.
#[derive(Clone, PartialEq, Eq, Hash, FromRow)]
pub struct Place {
    pub entry_id: Option<String>,
    pub field: Option<String>,
}

impl Place {
    pub const WHOLE_ITEM: Self = Self {
        entry_id: None,
        field: None,
    };
}

pub struct Places {
    places: HashSet<Place>,
    entry_ids: HashSet<String>,
}

impl FromIterator<Place> for Places {
    fn from_iter<Iter: IntoIterator<Item = Place>>(places: Iter) -> Self {
        let places: HashSet<Place> = places.into_iter().collect();
        let entry_ids = places.iter().filter_map(|place| place.entry_id.clone());
        Self {
            entry_ids: entry_ids.collect(),
            places,
        }
    }
}

impl Places {
    fn contain(&self, place: &Place) -> bool {
        self.places.contains(place)
    }

    /// The entry itself or one of its fields.
    fn touch_entry(&self, entry_id: &str) -> bool {
        self.entry_ids.contains(entry_id)
    }

    fn is_empty(&self) -> bool {
        self.places.is_empty()
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Side {
    Current,
    Pushed,
}

/// A place at which the User has to decide.
pub struct Dispute {
    pub place: Place,
    /// The side that the new state does not show.
    pub hidden_side: Side,
    /// What the hidden side has at the place; `None` if it deletes it.
    pub hidden_content: Option<String>,
}

/// What the Item shows after the push.
pub enum Shown {
    Current,
    Pushed,
    /// A state that no device sent, in the encoding of the pushed one.
    Merged {
        content: String,
        deleted: bool,
    },
}

pub struct Combined {
    pub shown: Shown,
    /// The new state has nothing of the current one, so that one can no longer be the common ancestor of a merge.
    pub drops_current: bool,
    pub disputes: Vec<Dispute>,
}

/// A pushed state and everything that decides what becomes of it.
pub struct Push<'a> {
    pub rules: Option<&'static ContentRules>,
    /// The common ancestor. `None` if the current state does not have everything that the parent changed: compared with
    /// it, the pushed state would lose these changes.
    pub parent: Option<EncodedState<'a>>,
    pub current: Option<EncodedState<'a>>,
    pub pushed: EncodedState<'a>,
    pub parent_is_current: bool,
    /// Where versions stay open after the push.
    pub open: Places,
    /// Where the pushed Revision carries a decision of the User.
    pub decided: Places,
    /// Those of them where another device was faster.
    pub already_decided: Places,
    /// Another device was faster, and the decision was between two contents of the whole Item.
    pub other_content_was_chosen: bool,
    /// Milliseconds since the epoch.
    pub received_at: i64,
}

impl Push<'_> {
    pub fn combine(&self) -> Combined {
        let Some(current) = self.current else {
            return self.accept();
        };
        let read = |encoded| self.rules?.read(encoded);
        let states = (
            self.rules,
            self.parent.and_then(read),
            read(current),
            read(self.pushed),
        );
        if let (Some(rules), Some(base), Some(current_state), Some(pushed)) = states
            && !(self.other_content_was_chosen && !rules.same_content(&current_state, &pushed))
        {
            let mut merge = Merge {
                rules,
                push: self,
                disputes: Vec::new(),
            };
            let merged = merge.items(&base, &current_state, &pushed);
            let disputes = merge.disputes;
            if self.parent_is_current && merged == pushed {
                return Combined {
                    shown: Shown::Pushed,
                    drops_current: false,
                    disputes,
                };
            }
            let deleted = merged.deleted;
            // Both devices deleted the Item, so nobody has to decide. But then the pushed state is not merged.
            let is_dispute_hidden = deleted && !disputes.is_empty();
            let content = merged.into_content(rules);
            if content.len() <= MAXIMUM_CONTENT_BYTES && !is_dispute_hidden {
                return Combined {
                    shown: Shown::Merged { content, deleted },
                    drops_current: false,
                    disputes,
                };
            }
        } else if self.parent_is_current && !(self.pushed.deleted && !self.open.is_empty()) {
            return self.accept();
        }
        self.whole_item_conflict(current)
    }

    /// The pushed state as it is, except for times in the future.
    fn accept(&self) -> Combined {
        let state = self
            .rules
            .and_then(|rules| Some((rules, rules.read(self.pushed)?)));
        let shown = state.and_then(|(rules, pushed)| {
            let entries = pushed
                .entries
                .iter()
                .map(|(id, entry)| (id.clone(), rules.entry_on_time(entry, self.received_at)));
            let entries = entries.collect();
            (entries != pushed.entries).then(|| Shown::Merged {
                deleted: pushed.deleted,
                content: State { entries, ..pushed }.into_content(rules),
            })
        });
        Combined {
            shown: shown.unwrap_or(Shown::Pushed),
            drops_current: false,
            disputes: Vec::new(),
        }
    }

    /// The current state stays, unless it deletes the Item.
    fn whole_item_conflict(&self, current: EncodedState<'_>) -> Combined {
        let pushed = self.pushed;
        if current == pushed || current.deleted && pushed.deleted {
            return Combined {
                shown: Shown::Current,
                drops_current: false,
                disputes: Vec::new(),
            };
        }
        let (shown, hidden_side, hidden) = if current.deleted {
            let content = match self.accept().shown {
                Shown::Merged { content, .. } => content,
                _ => pushed.content.to_owned(),
            };
            let shown = Shown::Merged {
                content,
                deleted: false,
            };
            (shown, Side::Current, current)
        } else {
            (Shown::Current, Side::Pushed, pushed)
        };
        Combined {
            drops_current: current.deleted,
            shown,
            disputes: vec![Dispute {
                place: Place::WHOLE_ITEM,
                hidden_side,
                hidden_content: (!hidden.deleted).then(|| hidden.content.to_owned()),
            }],
        }
    }
}

struct Merge<'a> {
    rules: &'static ContentRules,
    push: &'a Push<'a>,
    disputes: Vec<Dispute>,
}

impl Merge<'_> {
    fn items(&mut self, base: &State, current: &State, pushed: &State) -> State {
        let fields = self.fields(None, &base.fields, &current.fields, &pushed.fields);
        let entry_ids: BTreeSet<&String> = current
            .entries
            .keys()
            .chain(pushed.entries.keys())
            .collect();
        let mut entries = BTreeMap::new();
        for id in entry_ids {
            let [base, current, pushed] =
                [base, current, pushed].map(|state| state.entries.get(id));
            if let Some(entry) = self.entry(id, base, current, pushed) {
                entries.insert(id.clone(), entry);
            }
        }
        State {
            fields,
            entries,
            deleted: self.deleted(base, current, pushed),
        }
    }

    fn deleted(&mut self, base: &State, current: &State, pushed: &State) -> bool {
        let push = self.push;
        let hidden_side = match (current.deleted, pushed.deleted) {
            (false, false) => return false,
            (true, true) => return true,
            // One of the devices restored the Item.
            (true, false) if base.deleted => return false,
            (false, true) if base.deleted && !push.decided.contain(&Place::WHOLE_ITEM) => {
                return false;
            }
            (true, false) => {
                if self.rules.same_content(base, pushed) && push.decided.is_empty() {
                    return true;
                }
                Side::Current
            }
            (false, true) => {
                if self.rules.same_content(base, current)
                    && push.open.is_empty()
                    && push.already_decided.is_empty()
                {
                    return true;
                }
                Side::Pushed
            }
        };
        self.dispute(Place::WHOLE_ITEM, hidden_side, None);
        false
    }

    fn entry(
        &mut self,
        id: &str,
        base: Option<&Map<String, Value>>,
        current: Option<&Map<String, Value>>,
        pushed: Option<&Map<String, Value>>,
    ) -> Option<Map<String, Value>> {
        let push = self.push;
        let is_same = |entry| base.is_some_and(|base| self.rules.same_entry(base, entry));
        let place = Place {
            entry_id: Some(id.to_owned()),
            field: None,
        };
        match (current, pushed) {
            (None, None) => None,
            (Some(current), Some(pushed)) => {
                let nothing = Map::new();
                Some(self.fields(Some(id), base.unwrap_or(&nothing), current, pushed))
            }
            (Some(current), None) => {
                let is_deletion = base.is_some() || push.decided.touch_entry(id);
                if is_deletion {
                    if is_same(current)
                        && !push.open.touch_entry(id)
                        && !push.already_decided.touch_entry(id)
                    {
                        return None;
                    }
                    self.dispute(place, Side::Pushed, None);
                }
                Some(current.clone())
            }
            (None, Some(pushed)) => {
                if base.is_some() {
                    if is_same(pushed) && !push.decided.touch_entry(id) {
                        return None;
                    }
                    self.dispute(place, Side::Current, None);
                }
                Some(self.rules.entry_on_time(pushed, push.received_at))
            }
        }
    }

    /// Of an entry, or of the Item without an ID.
    fn fields(
        &mut self,
        entry_id: Option<&str>,
        base: &Map<String, Value>,
        current: &Map<String, Value>,
        pushed: &Map<String, Value>,
    ) -> Map<String, Value> {
        let names: BTreeSet<&String> = current.keys().chain(pushed.keys()).collect();
        let mut merged = Map::new();
        for name in names {
            let [base, current, pushed] = [base, current, pushed].map(|fields| fields.get(name));
            let value = if entry_id.is_some() && self.rules.is_volatile(name) {
                self.volatile_field(base, current, pushed)
            } else {
                let place = Place {
                    entry_id: entry_id.map(str::to_owned),
                    field: Some(name.clone()),
                };
                self.field(place, base, current, pushed)
            };
            if let Some(value) = value {
                merged.insert(name.clone(), value);
            }
        }
        merged
    }

    fn field(
        &mut self,
        place: Place,
        base: Option<&Value>,
        current: Option<&Value>,
        pushed: Option<&Value>,
    ) -> Option<Value> {
        let is_unchanged = pushed == base && !self.push.decided.contain(&place);
        let shown = if is_unchanged || pushed == current {
            current
        } else if current == base && !self.push.already_decided.contain(&place) {
            pushed
        } else if current.is_none() {
            self.dispute(place, Side::Current, None);
            pushed
        } else {
            self.dispute(place, Side::Pushed, pushed.map(Value::to_string));
            current
        };
        shown.cloned()
    }

    /// Compares the pushed time as the device sent it with the parent, which has it in the same form.
    fn volatile_field(
        &self,
        base: Option<&Value>,
        current: Option<&Value>,
        pushed: Option<&Value>,
    ) -> Option<Value> {
        if pushed == base {
            return current.cloned();
        }
        let pushed = pushed.map(|pushed| on_time(pushed, self.push.received_at));
        let time = |field: Option<&Value>| field.and_then(changed_at);
        if current == base || time(pushed.as_ref()) > time(current) {
            pushed
        } else {
            current.cloned()
        }
    }

    fn dispute(&mut self, place: Place, hidden_side: Side, hidden_content: Option<String>) {
        self.disputes.push(Dispute {
            place,
            hidden_side,
            hidden_content,
        });
    }
}
