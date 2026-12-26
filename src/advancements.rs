use crate::{
    BARREL, CHEST, SHULKER, TRAPPED_CHEST,
    api::{
        CriterionContext, CriterionTest, CriterionTestError, Identifier, PlayerRef, ServerHost,
        StatType,
    },
};
use std::sync::Arc;

pub(crate) const LOOTED_STAT: &str = "lootr:looted";

// 0342a42 validates triggers before a native mod can dispatch its own IDs.
// Only the exact shipped advancement files opt into the server-side fallback.
// Resolve the winning pack bytes on reload, never on a player's tick.
#[derive(Default)]
pub(crate) struct Definitions(Arc<std::sync::atomic::AtomicU16>);

// The native compiler stages src/ without data/. Keep a byte-exact
// template here and compare it with each packaged file in the tests.
macro_rules! child {
    ($id:literal, $parent:literal, $icon:literal $(, $frame:literal)?) => {
        (
            concat!("lootr:", $id),
            concat!(
                r#"{
  "parent": ""#,
                $parent,
                r#"",
  "display": {
    "icon": {
      "id": ""#,
                $icon,
                r#"",
      "count": 1
    },
    "title": {
      "translate": "lootr.advancements."#,
                $id,
                r#".title"
    },
    "description": {
      "translate": "lootr.advancements."#,
                $id,
                r#".description"
    },
"#, $($frame,)? r#"    "show_toast": true,
    "announce_to_chat": false
  },
  "criteria": {
    "opened": {
      "trigger": "minecraft:impossible"
    }
  }
}
"#
            )
            .as_bytes(),
        )
    };
}
const SHIPPED: &[(&str, &[u8])] = &[
    (
        "lootr:root",
        br#"{
  "display": {
    "icon": {
      "id": "minecraft:chest",
      "count": 1
    },
    "title": {
      "translate": "lootr.advancements.root.title"
    },
    "description": {
      "translate": "lootr.advancements.root.description"
    },
    "show_toast": false,
    "announce_to_chat": false,
    "background": "minecraft:gui/advancements/backgrounds/stone"
  },
  "criteria": {
    "chest_opened": {
      "trigger": "minecraft:impossible"
    },
    "trapped_chest": {
      "trigger": "minecraft:impossible"
    },
    "barrel_opened": {
      "trigger": "minecraft:impossible"
    },
    "shulker_opened": {
      "trigger": "minecraft:impossible"
    }
  },
  "requirements": [
    [
      "chest_opened",
      "trapped_chest",
      "barrel_opened",
      "shulker_opened"
    ]
  ]
}
"#,
    ),
    child!("1chest", "lootr:root", "minecraft:chest"),
    child!("trapped_chest", "lootr:root", "minecraft:trapped_chest"),
    child!("1barrel", "lootr:root", "minecraft:barrel"),
    child!("1shulker", "lootr:root", "minecraft:shulker_box"),
    child!("10loot", "lootr:1chest", "minecraft:gold_block"),
    child!("25loot", "lootr:10loot", "minecraft:emerald_block"),
    child!("50loot", "lootr:25loot", "minecraft:diamond_block"),
    child!(
        "100loot",
        "lootr:50loot",
        "minecraft:netherite_block",
        "    \"frame\": \"challenge\",\n"
    ),
];

fn winning_files<'a>(mut read: impl FnMut(&str) -> Option<&'a [u8]>) -> u16 {
    let mut mask = 0;
    for (i, &(id, bytes)) in SHIPPED.iter().enumerate() {
        if read(id) == Some(bytes) {
            mask |= 1 << i;
        }
    }
    mask
}

impl crate::api::ServerReloadListener for Definitions {
    fn prepare(
        &self,
        context: &crate::api::ServerReloadContext,
    ) -> Result<Box<dyn crate::api::ReloadApply>, crate::api::ReloadResourceError> {
        let next = winning_files(|id| context.read(&Identifier::parse(id).unwrap()));
        let live = self.0.clone();
        Ok(<dyn crate::api::ReloadApply>::new(move || {
            live.store(next, std::sync::atomic::Ordering::Release);
        }))
    }
}

fn child_id(block: &str) -> Option<&'static str> {
    match block {
        CHEST => Some("lootr:1chest"),
        TRAPPED_CHEST => Some("lootr:trapped_chest"),
        BARREL => Some("lootr:1barrel"),
        SHULKER => Some("lootr:1shulker"),
        _ => None,
    }
}

fn milestone(total: i32) -> Option<&'static str> {
    match total {
        10 => Some("lootr:10loot"),
        25 => Some("lootr:25loot"),
        50 => Some("lootr:50loot"),
        100 => Some("lootr:100loot"),
        _ => None,
    }
}

impl Definitions {
    fn award(&self, host: &mut dyn ServerHost, player: PlayerRef, id: &str, criterion: &str) {
        let Some(index) = SHIPPED.iter().position(|(key, _)| *key == id) else {
            return;
        };
        if self.0.load(std::sync::atomic::Ordering::Acquire) & (1 << index) == 0 {
            return;
        }
        let id = Identifier::parse(id).unwrap();
        if player
            .advancement_progress(host, &id)
            .is_some_and(|progress| !progress.done)
        {
            player.award_advancement(host, &id, Some(criterion));
        }
    }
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
        return Ok(min.is_none_or(|min| actual >= min) && max.is_none_or(|max| actual <= max));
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
pub(crate) fn opened(
    host: &mut dyn ServerHost,
    player: PlayerRef,
    block: &str,
    first_claim: bool,
    definitions: &Definitions,
) {
    if let Some(trigger) = opened_trigger(block) {
        // Feedback is best-effort. It must not change or roll back a saved claim.
        let _ = player.trigger_criterion(host, &trigger, Arc::new(Opened));
        definitions.award(host, player, "lootr:root", trigger.path());
        if let Some(child) = child_id(block) {
            definitions.award(host, player, child, "opened");
        }
    }
    if first_claim
        && player.award_stat(host, StatType::Custom, LOOTED_STAT, 1)
        && let Some(score) = player.stat(host, StatType::Custom, LOOTED_STAT)
    {
        let trigger = Identifier::parse("lootr:score").expect("valid Lootr criterion ID");
        let _ = player.trigger_criterion(host, &trigger, Arc::new(LootedScore(score)));
        if let Some(id) = milestone(score) {
            definitions.award(host, player, id, "opened");
        }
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
    fn shipped_advancements_are_private_and_use_only_the_owned_criteria() {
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
        assert_eq!(
            SHIPPED[0].1,
            include_bytes!("../data/lootr/advancement/root.json")
        );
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
            assert_eq!(
                json["criteria"]["opened"]["trigger"],
                "minecraft:impossible"
            );
            assert!(SHIPPED.contains(&(child_id(block).unwrap(), file.as_bytes())));
            assert!(alternatives.iter().any(|alt| alt == trigger.path()));
            assert_eq!(criteria[trigger.path()]["trigger"], "minecraft:impossible");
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
            assert_eq!(
                json["criteria"]["opened"]["trigger"],
                "minecraft:impossible"
            );
            assert!(SHIPPED.contains(&(milestone(count).unwrap(), file.as_bytes())));
            assert_eq!(milestone(count - 1), None);
            assert_eq!(milestone(count + 1), None);
        }
    }

    #[test]
    fn only_the_winning_unmodified_definition_opts_in() {
        let original = |id: &str| {
            SHIPPED
                .iter()
                .find(|(key, _)| *key == id)
                .map(|(_, bytes)| *bytes)
        };
        let all = (1 << SHIPPED.len()) - 1;
        assert_eq!(winning_files(original), all);
        assert_eq!(winning_files(|_| None), 0);
        for (i, (changed, _)) in SHIPPED.iter().enumerate() {
            let present = winning_files(|id| {
                if id == *changed {
                    Some(b"{}")
                } else {
                    original(id)
                }
            });
            assert_eq!(present, all ^ (1 << i));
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
