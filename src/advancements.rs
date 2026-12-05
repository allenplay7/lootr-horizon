use crate::api::serde_json::{self, Value};
use crate::{
    BARREL, CHEST, SHULKER, TRAPPED_CHEST,
    api::{
        CriterionContext, CriterionTest, CriterionTestError, Identifier, PlayerRef, Registrar,
        ServerHost, StatType,
    },
};
use std::sync::Arc;

const LOOTED_STAT: &str = "lootr:looted_stat";
const SCORE_TRIGGER: &str = "lootr:score";

pub(crate) fn register(registrar: &mut dyn Registrar) {
    registrar
        .register_custom_stat(LOOTED_STAT)
        .expect("register Lootr opening count");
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

struct Score(i32);

impl CriterionTest for Score {
    fn test(&self, context: &dyn CriterionContext) -> Result<bool, CriterionTestError> {
        let Ok(conditions) = serde_json::from_str::<Value>(&context.conditions_json()) else {
            return Ok(false);
        };
        Ok(score_matches(self.0, &conditions))
    }
}

fn score_matches(count: i32, conditions: &Value) -> bool {
    if !conditions.is_object() && !conditions.is_null() {
        return false;
    }
    let Some(score) = conditions.get("score") else {
        return true;
    };
    if let Some(exact) = score.as_i64().and_then(|n| i32::try_from(n).ok()) {
        return count == exact;
    }
    if let Some(bounds) = score.as_object() {
        let bound = |key: &str, compare: fn(i32, i32) -> bool| {
            bounds.get(key).is_none_or(|v| {
                v.as_i64()
                    .and_then(|n| i32::try_from(n).ok())
                    .is_some_and(|n| compare(count, n))
            })
        };
        return bounds.keys().all(|k| matches!(k.as_str(), "min" | "max"))
            && bound("min", |n, min| n >= min)
            && bound("max", |n, max| n <= max);
    }
    false
}

pub(crate) fn count_first_open(host: &mut dyn ServerHost, player: PlayerRef) {
    if player.award_stat(host, StatType::Custom, LOOTED_STAT, 1)
        && let Some(count) = player.stat(host, StatType::Custom, LOOTED_STAT)
    {
        let trigger = Identifier::parse(SCORE_TRIGGER).expect("valid Lootr score trigger");
        // Read the actual count: another mod may rewrite or cancel the award.
        let _ = player.trigger_criterion(host, &trigger, Arc::new(Score(count)));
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
    fn score_condition_handles_exact_and_bounded_values_without_accepting_bad_data() {
        use crate::api::serde_json::json;
        assert!(score_matches(10, &json!({"score": 10})));
        assert!(!score_matches(11, &json!({"score": 10})));
        assert!(score_matches(10, &json!({"score": {"min": 10, "max": 25}})));
        assert!(score_matches(25, &json!({"score": {"min": 10, "max": 25}})));
        assert!(!score_matches(26, &json!({"score": {"max": 25}})));
        assert!(score_matches(1, &Value::Null));
        for score in [
            json!(null),
            json!("10"),
            json!(10.5),
            json!({"mim": 10}),
            json!({"min": true}),
            json!({"max": i64::MAX}),
        ] {
            assert!(!score_matches(10, &json!({"score": score})));
        }
    }

    #[test]
    fn bundled_milestones_have_owner_only_rewards_and_ordered_thresholds() {
        let lang: Value =
            serde_json::from_str(include_str!("../assets/lootr/lang/en_us.json")).unwrap();
        for (n, parent, source) in [
            (
                10,
                "lootr:root",
                include_str!("../data/lootr/advancement/10loot.json"),
            ),
            (
                25,
                "lootr:10loot",
                include_str!("../data/lootr/advancement/25loot.json"),
            ),
            (
                50,
                "lootr:25loot",
                include_str!("../data/lootr/advancement/50loot.json"),
            ),
            (
                100,
                "lootr:50loot",
                include_str!("../data/lootr/advancement/100loot.json"),
            ),
        ] {
            let advance: Value = serde_json::from_str(source).unwrap();
            assert_eq!(advance["parent"], parent);
            assert_eq!(advance["display"]["show_toast"], true);
            assert_eq!(advance["display"]["announce_to_chat"], false);
            assert!(advance.get("rewards").is_none());
            for field in ["title", "description"] {
                let key = advance["display"][field]["translate"].as_str().unwrap();
                assert!(lang[key].as_str().is_some_and(|text| !text.is_empty()));
            }
            let score = &advance["criteria"]["score"];
            assert_eq!(score["trigger"], SCORE_TRIGGER);
            assert!(!score_matches(n - 1, &score["conditions"]));
            assert!(score_matches(n, &score["conditions"]));
            assert!(score_matches(n + 1, &score["conditions"]));
        }
    }

    #[test]
    fn shipped_advancements_use_private_feedback_and_the_same_triggers_as_rust() {
        use serde_json::Value;
        let root: Value =
            serde_json::from_str(include_str!("../data/lootr/advancement/root.json")).unwrap();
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
        for (block, file) in [
            (CHEST, include_str!("../data/lootr/advancement/1chest.json")),
            (
                TRAPPED_CHEST,
                include_str!("../data/lootr/advancement/trapped_chest.json"),
            ),
            (
                BARREL,
                include_str!("../data/lootr/advancement/1barrel.json"),
            ),
            (
                SHULKER,
                include_str!("../data/lootr/advancement/1shulker.json"),
            ),
        ] {
            let json: Value = serde_json::from_str(file).unwrap();
            check_display(&json, true);
            assert_eq!(json["parent"], "lootr:root");
            let trigger = opened_trigger(block).unwrap();
            assert_eq!(json["criteria"]["opened"]["trigger"], trigger.to_string());
            assert!(alternatives.iter().any(|alt| alt == trigger.path()));
            assert_eq!(criteria[trigger.path()]["trigger"], trigger.to_string());
        }
    }
}
