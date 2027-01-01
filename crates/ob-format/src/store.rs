//! A flat store of entities keyed by `entityId`, used to merge a snapshot with diffs.
//!
//! Snapshots (`Budget.yfull`) nest child entities inside their parents, while diffs
//! list every changed entity flat. The store flattens both, applies diffs with
//! version checks, then rebuilds the nested tree.

use indexmap::IndexMap;
use ob_model::{VersionStamp, VersionVector};
use serde_json::{Map, Value};

/// Parent type, the parent's array key, the child type, and the child's link to its parent.
pub(crate) const CHILD_SPECS: &[(&str, &str, &str, &str)] = &[
    (
        "masterCategory",
        "subCategories",
        "category",
        "masterCategoryId",
    ),
    (
        "monthlyBudget",
        "monthlySubCategoryBudgets",
        "monthlyCategoryBudget",
        "parentMonthlyBudgetId",
    ),
    (
        "transaction",
        "subTransactions",
        "subTransaction",
        "parentTransactionId",
    ),
    (
        "scheduledTransaction",
        "subTransactions",
        "subTransaction",
        "parentTransactionId",
    ),
    (
        "payee",
        "renameConditions",
        "payeeStringCondition",
        "parentPayeeId",
    ),
    ("payee", "locations", "location", "parentPayeeId"),
];

/// Entity type → key of the root collection that holds it.
pub(crate) const ROOT_COLLECTIONS: &[(&str, &str)] = &[
    ("account", "accounts"),
    ("payee", "payees"),
    ("masterCategory", "masterCategories"),
    ("monthlyBudget", "monthlyBudgets"),
    ("transaction", "transactions"),
    ("scheduledTransaction", "scheduledTransactions"),
    ("accountMapping", "accountMappings"),
];

/// Two edits of the same entity made without knowing about each other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    pub entity_id: String,
    pub kept: String,
    pub dropped: String,
}

#[derive(Debug, Default, Clone)]
pub(crate) struct Store {
    entities: IndexMap<String, Value>,
    /// What the writer of each diff-loaded entity knew: the startVersion of its diff.
    /// YNAB 4 leaves madeWithKnowledge null, so this is how a later edit made with
    /// knowledge of an earlier one is told apart from a concurrent edit.
    written_with: std::collections::HashMap<String, VersionVector>,
    /// What the snapshot knew; applies to entities still as the snapshot had them.
    base_knowledge: Option<VersionVector>,
    /// Child entities whose parent was not found when the tree was rebuilt.
    pub orphans: Vec<String>,
    pub conflicts: Vec<Conflict>,
}

fn str_field<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

fn stamp(v: &Value) -> Option<VersionStamp> {
    str_field(v, "entityVersion").and_then(|s| s.parse().ok())
}

fn knowledge(v: &Value) -> Option<VersionVector> {
    str_field(v, "madeWithKnowledge").and_then(|s| s.parse().ok())
}

impl Store {
    /// Loads a snapshot root object. Entities are inserted without version checks.
    pub fn from_snapshot(root: &Map<String, Value>) -> Store {
        let mut store = Store::default();
        for (_, key) in ROOT_COLLECTIONS {
            if let Some(Value::Array(items)) = root.get(*key) {
                for item in items {
                    store.insert_flattened(item.clone(), true, None);
                }
            }
        }
        if let Some(meta) = root.get("budgetMetaData").filter(|v| v.is_object()) {
            store.insert_flattened(meta.clone(), true, None);
        }
        store
    }

    /// Applies one diff item: the entity and any children nested inside it.
    #[cfg(test)]
    pub fn apply(&mut self, item: Value) {
        self.insert_flattened(item, false, None);
    }

    /// Records what the snapshot knew, for deciding against diff items.
    pub fn set_base_knowledge(&mut self, k: VersionVector) {
        self.base_knowledge = Some(k);
    }

    /// Applies one item of a diff whose writer knew `start` (its startVersion).
    pub fn apply_from_diff(&mut self, item: Value, start: &VersionVector) {
        self.insert_flattened(item, false, Some(start));
    }

    /// Inserts a local edit, replacing the stored entity without a version check.
    pub fn put(&mut self, item: Value) {
        self.insert_flattened(item, true, None);
    }

    /// The stored entity, flat (its nested child lists are empty; children are separate entities).
    pub fn get(&self, id: &str) -> Option<&Value> {
        self.entities.get(id)
    }

    /// Child entities of a type whose `link` field points at `parent_id`, in store order.
    pub fn children(&self, parent_id: &str, child_type: &str, link: &str) -> Vec<Value> {
        self.entities
            .values()
            .filter(|v| {
                str_field(v, "entityType") == Some(child_type)
                    && str_field(v, link) == Some(parent_id)
            })
            .cloned()
            .collect()
    }

    fn insert_flattened(&mut self, mut item: Value, force: bool, start: Option<&VersionVector>) {
        let Some(obj) = item.as_object_mut() else {
            return;
        };
        let Some(id) = obj
            .get("entityId")
            .and_then(Value::as_str)
            .map(str::to_owned)
        else {
            return;
        };
        let ty = obj
            .get("entityType")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();

        // Pull nested children out; they are stored as entities of their own.
        let mut children = Vec::new();
        for (parent_ty, key, _, link) in CHILD_SPECS {
            if *parent_ty != ty {
                continue;
            }
            if let Some(Value::Array(arr)) = obj.get_mut(*key) {
                for mut child in std::mem::take(arr) {
                    if let Some(c) = child.as_object_mut() {
                        c.entry(link.to_string())
                            .or_insert_with(|| Value::String(id.clone()));
                    }
                    children.push(child);
                }
            }
        }

        if force {
            self.written_with.remove(&id);
            self.entities.insert(id, item);
        } else {
            self.upsert(id, item, start);
        }
        for child in children {
            self.insert_flattened(child, force, start);
        }
    }

    fn upsert(&mut self, id: String, incoming: Value, start: Option<&VersionVector>) {
        let Some(existing) = self.entities.get(&id) else {
            self.record_writer(&id, start);
            self.entities.insert(id, incoming);
            return;
        };
        let inc_k = knowledge(&incoming).or_else(|| start.cloned());
        let ex_k = knowledge(existing)
            .or_else(|| self.written_with.get(&id).cloned())
            .or_else(|| self.base_knowledge.clone());
        if incoming_wins(
            &incoming,
            inc_k.as_ref(),
            existing,
            ex_k.as_ref(),
            &id,
            &mut self.conflicts,
        ) {
            self.record_writer(&id, start);
            self.entities.insert(id, incoming);
        }
    }

    fn record_writer(&mut self, id: &str, start: Option<&VersionVector>) {
        match start {
            Some(k) => {
                self.written_with.insert(id.to_owned(), k.clone());
            }
            None => {
                self.written_with.remove(id);
            }
        }
    }

    /// Rebuilds the snapshot-shaped root, using `base` for everything that isn't an entity.
    pub fn assemble(
        mut self,
        base: &Map<String, Value>,
        knowledge: &VersionVector,
    ) -> (Map<String, Value>, Vec<String>, Vec<Conflict>) {
        // Group children under their parents, in store order.
        let mut child_lists: IndexMap<(String, &'static str), Vec<Value>> = IndexMap::new();
        let types: IndexMap<String, String> = self
            .entities
            .iter()
            .map(|(id, v)| {
                (
                    id.clone(),
                    str_field(v, "entityType").unwrap_or_default().to_owned(),
                )
            })
            .collect();
        let mut child_ids = Vec::new();
        for (id, v) in &self.entities {
            let ty = types[id].as_str();
            for (parent_ty, key, child_ty, link) in CHILD_SPECS {
                if *child_ty != ty {
                    continue;
                }
                let Some(parent_id) = str_field(v, link) else {
                    continue;
                };
                if types.get(parent_id).map(String::as_str) == Some(*parent_ty) {
                    child_lists
                        .entry((parent_id.to_owned(), key))
                        .or_default()
                        .push(v.clone());
                    child_ids.push(id.clone());
                    break;
                }
            }
            if CHILD_SPECS.iter().any(|s| s.2 == ty) && child_ids.last() != Some(id) {
                self.orphans.push(id.clone());
            }
        }
        for id in child_ids.iter().chain(self.orphans.iter()) {
            self.entities.shift_remove(id);
        }

        // Put children back into their parents (nesting is one level deep in YNAB 4).
        let mut entities = self.entities;
        let mut root = base.clone();
        for (_, key) in ROOT_COLLECTIONS {
            root.insert(key.to_string(), Value::Array(Vec::new()));
        }
        for (id, mut v) in entities.drain(..) {
            let ty = types[&id].as_str();
            if let Some(obj) = v.as_object_mut() {
                for (parent_ty, key, _, _) in CHILD_SPECS {
                    if *parent_ty == ty {
                        if let Some(children) = child_lists.shift_remove(&(id.clone(), *key)) {
                            obj.insert(key.to_string(), Value::Array(children));
                        }
                    }
                }
            }
            if ty == "budgetMetaData" {
                root.insert("budgetMetaData".into(), v);
            } else if let Some((_, key)) = ROOT_COLLECTIONS.iter().find(|(t, _)| *t == ty) {
                if let Some(Value::Array(arr)) = root.get_mut(*key) {
                    arr.push(v);
                }
            }
        }
        let mut file_meta = match root.get("fileMetaData") {
            Some(Value::Object(m)) => m.clone(),
            _ => Map::new(),
        };
        file_meta.insert(
            "currentKnowledge".into(),
            Value::String(knowledge.to_string()),
        );
        root.insert("fileMetaData".into(), Value::Object(file_meta));
        (root, self.orphans, self.conflicts)
    }
}

/// Decides whether a diff item replaces the stored entity.
///
/// Counters order writes by the same device. Across devices, the knowledge
/// vectors tell us whether either writer had seen the other edit. If neither
/// had, keep a deterministic winner and report the conflict to the caller.
fn incoming_wins(
    incoming: &Value,
    incoming_knew: Option<&VersionVector>,
    existing: &Value,
    existing_knew: Option<&VersionVector>,
    id: &str,
    conflicts: &mut Vec<Conflict>,
) -> bool {
    let (Some(inc), Some(ex)) = (stamp(incoming), stamp(existing)) else {
        // Unversioned entities: the later write wins.
        return true;
    };
    if inc.device == ex.device {
        return inc.counter >= ex.counter;
    }
    if incoming_knew.is_some_and(|k| k.contains(&ex)) {
        return true;
    }
    if existing_knew.is_some_and(|k| k.contains(&inc)) {
        return false;
    }
    // Concurrent edits. Deterministic tie-break: higher counter, then device name.
    let wins = (inc.counter, &inc.device) > (ex.counter, &ex.device);
    let (kept, dropped) = if wins { (&inc, &ex) } else { (&ex, &inc) };
    conflicts.push(Conflict {
        entity_id: id.to_owned(),
        kept: kept.to_string(),
        dropped: dropped.to_string(),
    });
    wins
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn root(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn diff_child_lands_in_parent() {
        let base = root(json!({
            "masterCategories": [{"entityId": "M1", "entityType": "masterCategory", "entityVersion": "A-1",
                "subCategories": [{"entityId": "C1", "entityType": "category", "entityVersion": "A-1", "masterCategoryId": "M1", "name": "Old"}]}]
        }));
        let mut s = Store::from_snapshot(&base);
        s.apply(json!({"entityId": "C2", "entityType": "category", "entityVersion": "A-2", "masterCategoryId": "M1", "name": "New"}));
        s.apply(json!({"entityId": "C1", "entityType": "category", "entityVersion": "A-3", "masterCategoryId": "M1", "name": "Renamed"}));
        let (out, orphans, conflicts) = s.assemble(&base, &"A-3".parse().unwrap());
        assert!(orphans.is_empty() && conflicts.is_empty());
        let subs = &out["masterCategories"][0]["subCategories"];
        assert_eq!(subs.as_array().unwrap().len(), 2);
        assert_eq!(subs[0]["name"], "Renamed");
        assert_eq!(out["fileMetaData"]["currentKnowledge"], "A-3");
    }

    #[test]
    fn older_version_does_not_overwrite() {
        let base = root(
            json!({"accounts": [{"entityId": "X", "entityType": "account", "entityVersion": "A-5", "accountName": "Now"}]}),
        );
        let mut s = Store::from_snapshot(&base);
        s.apply(json!({"entityId": "X", "entityType": "account", "entityVersion": "A-4", "accountName": "Before"}));
        let (out, _, _) = s.assemble(&base, &"A-5".parse().unwrap());
        assert_eq!(out["accounts"][0]["accountName"], "Now");
    }

    #[test]
    fn concurrent_edits_are_reported() {
        let base = root(
            json!({"accounts": [{"entityId": "X", "entityType": "account", "entityVersion": "A-5", "accountName": "From A"}]}),
        );
        let mut s = Store::from_snapshot(&base);
        s.apply(json!({"entityId": "X", "entityType": "account", "entityVersion": "B-2", "madeWithKnowledge": "A-4,B-1", "accountName": "From B"}));
        let (out, _, conflicts) = s.assemble(&base, &"A-5,B-2".parse().unwrap());
        assert_eq!(conflicts.len(), 1);
        assert_eq!(out["accounts"][0]["accountName"], "From A");
    }

    #[test]
    fn edit_made_with_knowledge_wins_across_devices() {
        let base = root(
            json!({"accounts": [{"entityId": "X", "entityType": "account", "entityVersion": "A-5", "accountName": "From A"}]}),
        );
        let mut s = Store::from_snapshot(&base);
        s.apply(json!({"entityId": "X", "entityType": "account", "entityVersion": "B-2", "madeWithKnowledge": "A-5,B-1", "accountName": "From B"}));
        let (out, _, conflicts) = s.assemble(&base, &"A-5,B-2".parse().unwrap());
        assert!(conflicts.is_empty());
        assert_eq!(out["accounts"][0]["accountName"], "From B");
    }

    #[test]
    fn diff_start_version_counts_as_knowledge() {
        let mut s = Store::default();
        s.set_base_knowledge("A-90".parse().unwrap());
        s.put(json!({"entityId": "X", "entityType": "category", "entityVersion": "A-76", "name": "Rent"}));
        // Device C's counter is lower, but its diff started from knowledge of A-76.
        s.apply_from_diff(
            json!({"entityId": "X", "entityType": "category", "entityVersion": "C-3", "name": "Rent (noted)"}),
            &"A-90,C-2".parse().unwrap(),
        );
        assert_eq!(s.get("X").unwrap()["name"], "Rent (noted)");
        assert!(s.conflicts.is_empty());
        // A diff item the snapshot already reflects doesn't undo a later snapshot state.
        let mut s = Store::default();
        s.set_base_knowledge("A-90,B-5".parse().unwrap());
        s.put(json!({"entityId": "Y", "entityType": "account", "entityVersion": "A-80", "accountName": "Now"}));
        s.apply_from_diff(
            json!({"entityId": "Y", "entityType": "account", "entityVersion": "B-5", "accountName": "Old"}),
            &"A-10,B-4".parse().unwrap(),
        );
        assert_eq!(s.get("Y").unwrap()["accountName"], "Now");
        assert!(s.conflicts.is_empty());
    }
}
