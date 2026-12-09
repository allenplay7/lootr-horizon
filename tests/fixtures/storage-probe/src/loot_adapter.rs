//! Disposable third-party adapter fixture. Only the dedicated table is modified.
use api::{ContainerLootFilledEvent, LootConditionEvent, LootFunctionEvent, LootTableLoadEvent};
use mod_api as api;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

const TABLE: &str = "lootr_adapter_qa:chests/contract";
const CONDITION: &str = "lootr_storage_probe:fixture_gate";
const FUNCTION: &str = "lootr_storage_probe:fixture_amount";
pub(crate) const COMMAND: &str = "lootr-adapter-report";

#[derive(Default)]
pub(crate) struct Adapter {
    loads: AtomicU32,
    allowed: AtomicU32,
    denied: AtomicU32,
    callbacks_with_entity: AtomicU32,
    functions: AtomicU32,
    shared_fills: AtomicU32,
}

fn install_pools(table_id: &str, table: &mut Value) -> bool {
    if table_id != TABLE {
        return false;
    }
    let Some(pools) = table.get_mut("pools").and_then(Value::as_array_mut) else {
        return false;
    };
    // The server hook sees Horizon JSON, after pack translation.
    // Singular condition and modifier work in both the world and items engines.
    pools.extend([
        // Positive control for the independent load-time hook.
        json!({
            "rolls": 1,
            "entries": [{"type": "minecraft:item", "name": "minecraft:diamond"}]
        }),
        json!({
            "rolls": 1,
            "entries": [{
                "type": "minecraft:item", "name": "minecraft:emerald",
                "condition": {"type": CONDITION, "allow": true},
                "modifier": [{"type": FUNCTION, "amount": 3}]
            }]
        }),
        json!({
            "rolls": 1,
            "entries": [{
                "type": "minecraft:item", "name": "minecraft:gold_nugget",
                "condition": {"type": CONDITION, "allow": false}
            }]
        }),
    ]);
    true
}

fn decide(kind: &str, json: &Value) -> Option<bool> {
    if kind != CONDITION {
        return None;
    }
    Some(json.get("allow").and_then(Value::as_bool) == Some(true))
}

fn amount(kind: &str, json: &Value, old: i32) -> Option<i32> {
    (kind == FUNCTION && old == 1 && json.get("amount").and_then(Value::as_i64) == Some(3))
        .then_some(3)
}

impl Adapter {
    pub(crate) fn load(&self, event: &mut LootTableLoadEvent<'_>) {
        if install_pools(event.id, event.table) {
            self.loads.fetch_add(1, Relaxed);
        }
    }

    pub(crate) fn condition(&self, event: &mut LootConditionEvent<'_>) {
        if let Some(holds) = decide(event.kind, event.data) {
            event.holds = holds;
            if event.ctx.entity.is_some() || event.ctx.player.is_some() {
                self.callbacks_with_entity.fetch_add(1, Relaxed);
            }
            if holds {
                self.allowed.fetch_add(1, Relaxed);
            } else {
                self.denied.fetch_add(1, Relaxed);
            }
        }
    }

    pub(crate) fn function(&self, event: &mut LootFunctionEvent<'_>) {
        if let Some(count) = amount(event.kind, event.data, event.stack.count) {
            event.stack.count = count;
            self.functions.fetch_add(1, Relaxed);
        }
    }

    pub(crate) fn filled(&self, event: &ContainerLootFilledEvent<'_>) {
        if event.context.table == TABLE {
            self.shared_fills.fetch_add(1, Relaxed);
        }
    }

    pub(crate) fn report(&self) -> String {
        format!(
            "Lootr adapter loads={} allowed={} denied={} functions={} entity_context={} shared_fills={}",
            self.loads.load(Relaxed),
            self.allowed.load(Relaxed),
            self.denied.load(Relaxed),
            self.functions.load(Relaxed),
            self.callbacks_with_entity.load(Relaxed),
            self.shared_fills.load(Relaxed)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_only_the_named_fixture_preserving_pools_and_other_fields() {
        let source = json!({"pools": [{"rolls": 1}], "random_sequence": "lootr_adapter_qa:test"});
        let mut table = source.clone();
        assert!(!install_pools(
            "minecraft:chests/simple_dungeon",
            &mut table
        ));
        assert_eq!(table, source);
        assert!(install_pools(TABLE, &mut table));
        assert_eq!(table["pools"][0], source["pools"][0]);
        assert_eq!(table["random_sequence"], source["random_sequence"]);
        assert_eq!(table["pools"].as_array().unwrap().len(), 4);
        let gated = &table["pools"][2]["entries"][0];
        assert_eq!(gated["modifier"][0], json!({"type": FUNCTION, "amount": 3}));
        assert_eq!(
            gated["condition"],
            json!({"type": CONDITION, "allow": true})
        );
        assert!(gated.get("conditions").is_none());
        assert!(gated.get("functions").is_none());
        assert_eq!(
            table["pools"][3]["entries"][0]["condition"],
            json!({"type": CONDITION, "allow": false})
        );

        let mut malformed = json!({"pools": false});
        assert!(!install_pools(TABLE, &mut malformed));
        assert_eq!(malformed, json!({"pools": false}));
    }

    #[test]
    fn callback_dispatch_is_typed_and_does_not_claim_another_mods_kind() {
        assert_eq!(decide(CONDITION, &json!({"allow": true})), Some(true));
        assert_eq!(decide(CONDITION, &json!({"allow": false})), Some(false));
        assert_eq!(decide(CONDITION, &json!({"allow": "true"})), Some(false));
        assert_eq!(decide("other:fixture_gate", &json!({"allow": true})), None);
        assert_eq!(amount(FUNCTION, &json!({"amount": 3}), 1), Some(3));
        for (kind, value, old) in [
            (FUNCTION, json!({"amount": 3}), 2),
            (FUNCTION, json!({"amount": "3"}), 1),
            (FUNCTION, json!({"amount": i64::MAX}), 1),
            ("other:fixture_amount", json!({"amount": 3}), 1),
        ] {
            assert_eq!(amount(kind, &value, old), None);
        }
    }
}
