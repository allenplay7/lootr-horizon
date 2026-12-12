use crate::{
    BARREL, CHEST, SHULKER, TRAPPED_CHEST,
    api::{
        CriterionContext, CriterionTest, CriterionTestError, Identifier, PlayerRef, ServerHost,
        StatType,
    },
};
use std::sync::Arc;

pub(crate) const LOOTED_STAT: &str = "lootr:looted";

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

struct LootedScore(i32);

fn integer_field(json: &str, key: &str) -> Result<Option<i64>, ()> {
    let needle = format!("\"{key}\"");
    let Some(offset) = json.find(&needle) else {
        return Ok(None);
    };
    let value = json[offset + needle.len()..]
        .trim_start()
        .strip_prefix(':')
        .ok_or(())?
        .trim_start();
    let length = value
        .char_indices()
        .take_while(|(index, character)| {
            character.is_ascii_digit() || (*index == 0 && *character == '-')
        })
        .map(|(index, character)| index + character.len_utf8())
        .last()
        .ok_or(())?;
    value[..length].parse().map(Some).map_err(|_| ())
}

fn score_matches(json: &str, actual: i64) -> Result<bool, ()> {
    let json = json.trim();
    if !json.starts_with('{') || !json.ends_with('}') {
        return Err(());
    }
    let needle = "\"score\"";
    let Some(offset) = json.find(needle) else {
        return Ok(false);
    };
    let value = json[offset + needle.len()..]
        .trim_start()
        .strip_prefix(':')
        .ok_or(())?
        .trim_start();
    if value.starts_with('{') {
        let end = value.find('}').ok_or(())?;
        let range = &value[..=end];
        let min = integer_field(range, "min")?;
        let max = integer_field(range, "max")?;
        return Ok(
            min.is_none_or(|min| actual >= min) && max.is_none_or(|max| actual <= max)
        );
    }
    let exact = integer_field(json, "score")?.ok_or(())?;
    Ok(actual == exact)
}

impl CriterionTest for LootedScore {
    fn test(&self, criterion: &dyn CriterionContext) -> Result<bool, CriterionTestError> {
        score_matches(&criterion.conditions_json(), i64::from(self.0))
            .map_err(|()| CriterionTestError::Unavailable)
    }
}

/// Fire in the owner's server context after their personal menu opens. The
/// host owns advancement progress and awards each advancement only once.
/// Reopening an old claim can earn a new advancement without rerolling loot.
pub(crate) fn opened(host: &mut dyn ServerHost, player: PlayerRef, block: &str, first_claim: bool) {
    if let Some(trigger) = opened_trigger(block) {
        // Feedback is best-effort. It must not change or roll back a saved claim.
        let _ = player.trigger_criterion(host, &trigger, Arc::new(Opened));
    }
    if first_claim
        && player.award_stat(host, StatType::Custom, LOOTED_STAT, 1)
        && let Some(score) = player.stat(host, StatType::Custom, LOOTED_STAT)
    {
        let trigger = Identifier::parse("lootr:score").expect("valid Lootr criterion ID");
        let _ = player.trigger_criterion(host, &trigger, Arc::new(LootedScore(score)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Conditions(&'static str);

    impl CriterionContext for Conditions {
        fn conditions_json(&self) -> String {
            self.0.into()
        }

        fn item(&self, _: &str, _: &crate::api::ItemStack) -> bool {
            false
        }
    }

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
        for (count, parent, icon, file) in [
            (
                10,
                "lootr:1chest",
                "minecraft:gold_block",
                include_str!("../data/lootr/advancement/10loot.json"),
            ),
            (
                25,
                "lootr:10loot",
                "minecraft:emerald_block",
                include_str!("../data/lootr/advancement/25loot.json"),
            ),
            (
                50,
                "lootr:25loot",
                "minecraft:diamond_block",
                include_str!("../data/lootr/advancement/50loot.json"),
            ),
            (
                100,
                "lootr:50loot",
                "minecraft:netherite_block",
                include_str!("../data/lootr/advancement/100loot.json"),
            ),
        ] {
            let json: Value = serde_json::from_str(file).unwrap();
            check_display(&json, true);
            assert_eq!(json["parent"], parent);
            assert_eq!(json["display"]["icon"]["id"], icon);
            assert_eq!(json["criteria"]["opened"]["trigger"], "lootr:score");
            assert_eq!(json["criteria"]["opened"]["conditions"]["score"], count);
        }
    }

    #[test]
    fn looted_score_accepts_exact_and_bounded_conditions() {
        let ten = LootedScore(10);
        assert_eq!(ten.test(&Conditions(r#"{"score":10}"#)), Ok(true));
        assert_eq!(ten.test(&Conditions(r#"{"score":25}"#)), Ok(false));
        assert_eq!(
            ten.test(&Conditions(r#"{"score":{"min":10,"max":25}}"#)),
            Ok(true)
        );
        assert_eq!(ten.test(&Conditions(r#"{"score":{"min":11}}"#)), Ok(false));
        assert_eq!(ten.test(&Conditions("{}")), Ok(false));
        assert_eq!(
            ten.test(&Conditions("not-json")),
            Err(CriterionTestError::Unavailable)
        );
    }
}
