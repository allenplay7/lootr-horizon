use crate::{
    BARREL, CHEST, SHULKER, TRAPPED_CHEST,
    api::{CriterionContext, CriterionTest, CriterionTestError, Identifier, PlayerRef, ServerHost},
};
use std::sync::Arc;

const DEFINITIONS: [(&str, &[u8]); 5] = [
    (
        "advancement/lootr:root",
        include_bytes!("../data/lootr/advancement/root.json"),
    ),
    (
        "advancement/lootr:1chest",
        include_bytes!("../data/lootr/advancement/1chest.json"),
    ),
    (
        "advancement/lootr:trapped_chest",
        include_bytes!("../data/lootr/advancement/trapped_chest.json"),
    ),
    (
        "advancement/lootr:1barrel",
        include_bytes!("../data/lootr/advancement/1barrel.json"),
    ),
    (
        "advancement/lootr:1shulker",
        include_bytes!("../data/lootr/advancement/1shulker.json"),
    ),
];

/// Supply the definitions when the host opens or reloads a saved world.
/// A world datapack can still override its own copy via Horizon's stack.
pub(crate) fn contribute(event: &mut crate::api::DataPackFilesEvent<'_>) {
    event.files.extend(
        DEFINITIONS
            .iter()
            .map(|(key, bytes)| (key.to_string(), bytes.to_vec())),
    );
}

fn opened_trigger(block: &str) -> Option<Identifier> {
    let id = match block {
        CHEST => "lootr:chest_opened",
        TRAPPED_CHEST => "lootr:trapped_chest",
        BARREL => "lootr:barrel_opened",
        SHULKER => "lootr:shulker_opened",
        _ => return None,
    };
    Some(Identifier::parse(id).expect("valid Lootr criterion ID"))
}

// The host checks the optional player predicate after this unconditional
// container-type test, so data packs can still filter the opening player.
struct Opened;

impl CriterionTest for Opened {
    fn test(&self, _: &dyn CriterionContext) -> Result<bool, CriterionTestError> {
        Ok(true)
    }
}

/// Fire in the owner's server context after their personal menu opens. The
/// host owns advancement progress and awards each advancement only once.
/// Reopening an old claim can earn a new advancement without rerolling loot.
pub(crate) fn opened(host: &mut dyn ServerHost, player: PlayerRef, block: &str) {
    if let Some(trigger) = opened_trigger(block) {
        // Feedback is best-effort. It must not change or roll back a saved claim.
        let _ = player.trigger_criterion(host, &trigger, Arc::new(Opened));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_converted_block_kinds_have_personal_open_triggers() {
        for (block, expected) in [
            (CHEST, "lootr:chest_opened"),
            (TRAPPED_CHEST, "lootr:trapped_chest"),
            (BARREL, "lootr:barrel_opened"),
            (SHULKER, "lootr:shulker_opened"),
        ] {
            assert_eq!(opened_trigger(block).unwrap().to_string(), expected);
        }
        for block in [
            "minecraft:chest",
            "minecraft:trapped_chest",
            "minecraft:barrel",
            "minecraft:shulker_box",
            "other_mod:lootr_chest",
            "lootr:personal_loot",
        ] {
            assert_eq!(opened_trigger(block), None, "{block}");
        }
    }

    #[test]
    fn shipped_advancements_use_private_feedback_and_the_same_triggers_as_rust() {
        use serde_json::Value;
        let mut files = Vec::new();
        contribute(&mut crate::api::DataPackFilesEvent { files: &mut files });
        let mut files: std::collections::HashMap<_, _> = files.into_iter().collect();
        assert_eq!(files.len(), 5);
        let mut definition = |id: &str| {
            serde_json::from_slice::<Value>(
                &files.remove(&format!("advancement/lootr:{id}")).unwrap(),
            )
            .unwrap()
        };
        let root = definition("root");
        let lang: Value =
            serde_json::from_str(include_str!("../assets/lootr/lang/en_us.json")).unwrap();
        let check_display = |json: &Value, toast| {
            assert_eq!(json["display"]["announce_to_chat"], false);
            assert_eq!(json["display"]["show_toast"], toast);
            assert!(json.get("rewards").is_none());
            for field in ["title", "description"] {
                let key = json["display"][field]["translate"].as_str().unwrap();
                assert!(lang[key].as_str().is_some_and(|text| !text.is_empty()));
            }
        };
        check_display(&root, false);
        let requirements = root["requirements"].as_array().unwrap();
        assert_eq!(requirements.len(), 1, "the root accepts any supported type");
        let alternatives = requirements[0].as_array().unwrap();
        let criteria = root["criteria"].as_object().unwrap();
        assert_eq!(alternatives.len(), 4);
        assert_eq!(criteria.len(), 4);
        for (block, id) in [
            (CHEST, "1chest"),
            (TRAPPED_CHEST, "trapped_chest"),
            (BARREL, "1barrel"),
            (SHULKER, "1shulker"),
        ] {
            let json = definition(id);
            check_display(&json, true);
            assert_eq!(json["parent"], "lootr:root");
            let trigger = opened_trigger(block).unwrap();
            assert_eq!(json["criteria"]["opened"]["trigger"], trigger.to_string());
            assert!(alternatives.iter().any(|alt| alt == trigger.path()));
            assert_eq!(criteria[trigger.path()]["trigger"], trigger.to_string());
        }
    }
}
