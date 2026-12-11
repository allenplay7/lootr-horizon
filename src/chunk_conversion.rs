//! Loaded-chunk conversion, adapted from craftorio/horizon-lootr-public-fork's
//! MIT-licensed src/convert.rs (af7e0ff). World writes wait for the next level
//! pre-tick, as the pinned host's chunk-load contract requires.
use crate::api::{Compound, LevelRef, ServerHost};
use crate::{Settings, storage};
use std::collections::HashMap;
use std::sync::Mutex;

fn eligible(
    kind: &str,
    block: &str,
    pos: [i32; 3],
    data: &Compound,
    dimension: &str,
    settings: &Settings,
) -> bool {
    if crate::replacement(block).and_then(crate::vanilla_entity_kind) != Some(kind) {
        return false;
    }
    let Some(table) = storage::table(data, "LootTable") else {
        return false;
    };
    settings.allows_conversion(dimension, &table)
        && storage::portable_conversion_title(data, kind, pos, false).is_ok()
}

fn partner_offset(facing: &str, half: &str) -> Option<[i32; 2]> {
    let clockwise = match facing {
        "north" => [1, 0],
        "east" => [0, 1],
        "south" => [-1, 0],
        "west" => [0, -1],
        _ => return None,
    };
    match half {
        "left" => Some(clockwise),
        "right" => Some(clockwise.map(|n| -n)),
        _ => None,
    }
}

fn partner_loaded(host: &dyn ServerHost, level: LevelRef, pos: [i32; 3], block: &str) -> bool {
    if !matches!(block, "minecraft:chest" | "minecraft:trapped_chest") {
        return true;
    }
    let Some(half) = level.block_property(host, pos, "type") else {
        return false;
    };
    if half == "single" {
        return true;
    }
    let Some(facing) = level.block_property(host, pos, "facing") else {
        return false;
    };
    let Some([dx, dz]) = partner_offset(&facing, &half) else {
        return false;
    };
    let (Some(x), Some(z)) = (pos[0].checked_add(dx), pos[2].checked_add(dz)) else {
        return false;
    };
    let other = [x, pos[1], z];
    let other_half = if half == "left" { "right" } else { "left" };
    level.is_loaded(host, other)
        && level
            .block(host, other)
            .is_some_and(|at| at.id(host) == block)
        && level.block_property(host, other, "type").as_deref() == Some(other_half)
        && level.block_property(host, other, "facing").as_deref() == Some(facing.as_str())
}

fn convert_chunk(
    host: &mut dyn ServerHost,
    level: LevelRef,
    chunk: [i32; 2],
    settings: &Settings,
) -> usize {
    let Some((bottom, height)) = level.height(host) else {
        return 0;
    };
    let (Some(x), Some(z), Some(top)) = (
        chunk[0].checked_mul(16),
        chunk[1].checked_mul(16),
        bottom.checked_add(height),
    ) else {
        return 0;
    };
    let (Some(right), Some(far)) = (x.checked_add(16), z.checked_add(16)) else {
        return 0;
    };
    let Some(found) = level.block_entities(host, [x, bottom, z], [right, top, far]) else {
        return 0;
    };
    let mut converted = 0;
    for at in found {
        let Some(block) = level.block(host, at.pos) else {
            continue;
        };
        let block = block.id(host);
        let Some(data) = host
            .block_entity(level, at.pos)
            .and_then(|entity| entity.data(host))
        else {
            continue;
        };
        if eligible(
            &at.id,
            &block,
            at.pos,
            &data,
            level.dimension_id(),
            settings,
        ) && partner_loaded(host, level, at.pos, &block)
            && let Some(target) = crate::replacement(&block)
            && crate::convert(host, level, at.pos, target, settings).is_some()
        {
            converted += 1;
        }
    }
    converted
}

/// Cap the outstanding operator requests, independently of normal streaming.
const MAX_OPERATOR_CHUNKS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Request {
    Load,
    Operator,
}

#[derive(Debug, PartialEq, Eq)]
pub enum QueueResult {
    Added,
    AlreadyQueued,
    Full,
}

/// Only chunk identities cross the hook. No block entities or world writes are retained.
#[derive(Default)]
pub struct Recheck {
    chunks: Mutex<HashMap<(String, [i32; 2]), Request>>,
}

pub fn chunk_at(pos: [i32; 3]) -> [i32; 2] {
    [pos[0].div_euclid(16), pos[2].div_euclid(16)]
}

impl Recheck {
    pub fn add(&self, dimension: &str, chunk: [i32; 2]) {
        self.chunks
            .lock()
            .unwrap()
            .entry((dimension.to_owned(), chunk))
            .or_insert(Request::Load);
    }

    pub fn queue_operator(&self, dimension: &str, chunk: [i32; 2]) -> QueueResult {
        let mut queued = self.chunks.lock().unwrap();
        let key = (dimension.to_owned(), chunk);
        if queued.get(&key) == Some(&Request::Operator) {
            return QueueResult::AlreadyQueued;
        }
        if queued
            .values()
            .filter(|request| **request == Request::Operator)
            .count()
            >= MAX_OPERATOR_CHUNKS
        {
            return QueueResult::Full;
        }
        // Upgrade a pending automatic request without adding a second scan.
        queued.insert(key, Request::Operator);
        QueueResult::Added
    }

    pub fn forget(&self, dimension: &str, chunk: [i32; 2]) {
        self.chunks
            .lock()
            .unwrap()
            .remove(&(dimension.to_owned(), chunk));
    }

    pub fn clear_dimension(&self, dimension: &str) {
        self.chunks
            .lock()
            .unwrap()
            .retain(|(id, _), _| id != dimension);
    }

    fn take(&self, dimension: &str, automatic: bool) -> Vec<[i32; 2]> {
        let mut queue = self.chunks.lock().unwrap();
        let mut chunks: Vec<_> = queue
            .extract_if(|(id, _), _| id == dimension)
            .filter_map(|((_, pos), request)| {
                (automatic || request == Request::Operator).then_some(pos)
            })
            .collect();
        chunks.sort_unstable();
        chunks
    }

    /// First later pre-tick, before that tick's streaming can copy departing chunks for saving.
    /// A hopper may already have ticked on the arrival tick. This is not a pre-fill hook.
    pub fn process(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        settings: &Settings,
    ) -> usize {
        let chunks = self.take(level.dimension_id(), settings.convert_on_chunk_load());
        if !settings.conversion_enabled() {
            return 0;
        }
        chunks
            .into_iter()
            .filter_map(|chunk| {
                level
                    .chunk_ref(host, chunk)
                    .filter(|handle| handle.loaded(host))
                    .map(|_| convert_chunk(host, level, chunk, settings))
            })
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::Tag;

    const POS: [i32; 3] = [9, 27, 9];
    const TABLE: &str = "minecraft:chests/buried_treasure";

    fn pending() -> Compound {
        let mut data = Compound::new();
        data.insert("LootTable".into(), Tag::String(TABLE.into()));
        data.insert("LootTableSeed".into(), Tag::Long(-1234567890123));
        data
    }

    fn accepted(data: &Compound, settings: &Settings) -> bool {
        eligible(
            "minecraft:chest",
            "minecraft:chest",
            POS,
            data,
            "minecraft:overworld",
            settings,
        )
    }

    #[test]
    fn automatic_conversion_leaves_uncertain_or_stored_metadata_untouched() {
        let settings = Settings::default();
        assert!(accepted(&pending(), &settings));
        for (key, value) in [
            ("Items", Tag::List(vec![Tag::Compound(Compound::new())])),
            ("Items", Tag::String("malformed".into())),
            ("LootTableSeed", Tag::Int(1)),
            ("CustomName", Tag::String("Named treasure".into())),
            ("Lock", Tag::String("".into())),
            ("lock", Tag::Compound(Compound::new())),
            (
                "components",
                Tag::Compound({
                    let mut components = Compound::new();
                    components.insert("example:custom".into(), Tag::Int(1));
                    components
                }),
            ),
            ("qa_marker", Tag::Int(23)),
            ("id", Tag::String("example:chest".into())),
            ("x", Tag::Int(10)),
            ("keepPacked", Tag::Byte(1)),
        ] {
            let mut data = pending();
            data.insert(key.into(), value);
            assert!(
                !accepted(&data, &settings),
                "automatic conversion accepted {key}"
            );
        }
        let mut data = pending();
        data.remove(&"LootTable".into());
        assert!(
            !accepted(&data, &settings),
            "ordinary storage must remain vanilla"
        );
    }

    #[test]
    fn chunk_conversion_honors_filters_and_typed_vanilla_container_identity() {
        let data = pending();
        let settings = Settings::default();
        for id in [
            "minecraft:chest",
            "minecraft:trapped_chest",
            "minecraft:barrel",
            "minecraft:shulker_box",
        ] {
            assert!(eligible(
                id,
                id,
                POS,
                &data,
                "minecraft:overworld",
                &settings
            ));
        }
        assert!(eligible(
            "minecraft:shulker_box",
            "minecraft:red_shulker_box",
            POS,
            &data,
            "minecraft:overworld",
            &settings
        ));
        assert!(!eligible(
            "example:chest",
            "minecraft:chest",
            POS,
            &data,
            "minecraft:overworld",
            &settings
        ));
        assert!(!eligible(
            "minecraft:chest",
            "minecraft:barrel",
            POS,
            &data,
            "minecraft:overworld",
            &settings
        ));
        assert!(!eligible(
            "lootr:personal_loot",
            crate::CHEST,
            POS,
            &data,
            "minecraft:overworld",
            &settings
        ));
        for config in [
            "disable_conversion = true",
            "dimension_blacklist = minecraft:overworld",
            "loot_table_blacklist = minecraft:chests/buried_treasure",
            "loot_modid_blacklist = minecraft",
        ] {
            assert!(
                !accepted(&data, &Settings::parse(config).unwrap()),
                "ignored {config}"
            );
        }
        let mut data = data;
        data.insert("Items".into(), Tag::List(Vec::new()));
        data.insert("LootTableSeed".into(), Tag::Long(0));
        data.insert("x".into(), Tag::Int(9));
        data.insert("y".into(), Tag::Int(27));
        data.insert("z".into(), Tag::Int(9));
        data.insert("components".into(), Tag::Compound(Compound::new()));
        assert!(accepted(&data, &settings));
    }

    #[test]
    fn queued_chunks_are_deduplicated_and_cleared_for_the_correct_level() {
        let queue = Recheck::default();
        queue.add("minecraft:overworld", [0, 0]);
        queue.add("minecraft:overworld", [0, 0]);
        queue.add("minecraft:the_nether", [0, 0]);
        queue.add("minecraft:overworld", [1, 0]);
        queue.forget("minecraft:overworld", [1, 0]);
        assert_eq!(queue.take("minecraft:overworld", true), vec![[0, 0]]);
        assert!(queue.take("minecraft:overworld", true).is_empty());
        queue.clear_dimension("minecraft:overworld");
        assert_eq!(queue.take("minecraft:the_nether", true), vec![[0, 0]]);
        queue.add("minecraft:overworld", [2, -1]);
        queue.clear_dimension("minecraft:overworld");
        assert!(queue.take("minecraft:overworld", true).is_empty());
    }
    #[test]
    fn forced_chunks_coalesce_with_loads_without_reenabling_other_automatic_work() {
        let q = Recheck::default();
        q.add("overworld", [-1, -2]);
        q.add("overworld", [1, 0]);
        assert_eq!(q.queue_operator("overworld", [-1, -2]), QueueResult::Added);
        q.add("overworld", [-1, -2]);
        assert_eq!(
            q.queue_operator("overworld", [-1, -2]),
            QueueResult::AlreadyQueued
        );
        assert_eq!(q.queue_operator("nether", [-1, -2]), QueueResult::Added);
        assert_eq!(chunk_at([-1, 64, -17]), [-1, -2]);
        assert_eq!(q.take("overworld", false), vec![[-1, -2]]);
        assert!(q.take("overworld", true).is_empty());
        q.forget("nether", [-1, -2]);
        assert!(q.take("nether", false).is_empty());
    }

    #[test]
    fn operator_backlog_is_bounded_and_unloads_release_slots() {
        let q = Recheck::default();
        for i in 0..MAX_OPERATOR_CHUNKS as i32 {
            assert_eq!(q.queue_operator("overworld", [i, 0]), QueueResult::Added);
        }
        assert_eq!(
            q.queue_operator("overworld", [0, 0]),
            QueueResult::AlreadyQueued
        );
        assert_eq!(q.queue_operator("nether", [0, 0]), QueueResult::Full);
        q.forget("overworld", [0, 0]);
        assert_eq!(q.queue_operator("nether", [0, 0]), QueueResult::Added);
        q.clear_dimension("nether");
        assert!(q.take("nether", false).is_empty());
        assert_eq!(q.take("overworld", false).len(), MAX_OPERATOR_CHUNKS - 1);
    }
}
