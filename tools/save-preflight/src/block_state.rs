//! Resolve a saved Java 1.21.1 location through its section state palette.
use super::{Result, list, string};
use horizon_core::{nbt::Tag, position::BlockPos, storage::PackedStorage};

const SECTION_SIZE: usize = 4096;

pub(super) fn at(chunk: &Tag, [x, y, z]: [i32; 3]) -> Result<&Tag> {
    let section_y = i8::try_from(y.div_euclid(16)).map_err(|_| "invalid saved section height")?;
    let mut sections = list(chunk, "sections")?
        .iter()
        .filter(|s| s.get("Y") == Some(&Tag::Byte(section_y)));
    let section = sections.next().ok_or("missing block-state section")?;
    if sections.next().is_some() {
        return Err("duplicate block-state sections".into());
    }
    let states = section.get("block_states").ok_or("missing block states")?;
    let palette = list(states, "palette")?;
    let index = match palette.len() {
        0 => return Err("empty block-state palette".into()),
        1 => {
            if states.get("data").is_some() {
                return Err("unexpected data on uniform block-state palette".into());
            }
            0
        }
        2..=SECTION_SIZE => {
            let Some(Tag::LongArray(data)) = states.get("data") else {
                return Err("nonuniform block-state palette is missing packed data".into());
            };
            let bits = (usize::BITS - (palette.len() - 1).leading_zeros()).max(4) as u8;
            let packed = PackedStorage::from_words(
                bits,
                SECTION_SIZE,
                data.iter().map(|&n| n as u64).collect(),
            )
            .map_err(|e| format!("invalid block-state storage: {e}"))?;
            packed
                .get(BlockPos::new(x, y, z).section_index())
                .map_err(|e| e.to_string())? as usize
        }
        _ => return Err("oversized block-state palette".into()),
    };
    palette
        .get(index)
        .ok_or_else(|| "block-state index outside palette".into())
}

pub(super) fn destination(state: &Tag, kind: &str) -> Result<String> {
    destination_fields(state, kind, "Name", "Properties")
}

pub(super) fn upgraded_destination(state: &Tag, kind: &str) -> Result<String> {
    // The pinned DataFixer changes these field names at version 5006.
    destination_fields(state, kind, "id", "properties")
}

fn destination_fields(state: &Tag, kind: &str, id: &str, properties: &str) -> Result<String> {
    if string(state, id)? != kind {
        return Err("block-state name does not match the saved Lootr block entity".into());
    }
    let Some(props @ Tag::Compound(properties)) = state.get(properties) else {
        return Err("missing block-state properties".into());
    };
    let facing = string(props, "facing")?;
    let horizontal = matches!(facing.as_str(), "north" | "south" | "west" | "east");
    let boolean = |key: &str| -> Result<String> {
        let value = string(props, key)?;
        if !matches!(value.as_str(), "true" | "false") {
            return Err(format!("invalid block-state {key}"));
        }
        Ok(value)
    };
    match kind {
        "lootr:lootr_chest" | "lootr:lootr_trapped_chest" => {
            if !horizontal || properties.len() != 3 {
                return Err("unsupported chest block-state properties".into());
            }
            if string(props, "type")? != "single" {
                return Err("paired Lootr chest must be handled separately".into());
            }
            let waterlogged = boolean("waterlogged")?;
            Ok(format!(
                "{kind}[facing={facing},type=single,waterlogged={waterlogged}]"
            ))
        }
        "lootr:lootr_barrel" => {
            if !(horizontal || matches!(facing.as_str(), "up" | "down")) || properties.len() != 2 {
                return Err("unsupported barrel block-state properties".into());
            }
            // Horizon's barrel has no open property. No menu session survives
            // a stopped save, so only the durable facing is carried over.
            boolean("open")?;
            Ok(format!("{kind}[facing={facing}]"))
        }
        "lootr:lootr_shulker" => {
            if !(horizontal || matches!(facing.as_str(), "up" | "down")) || properties.len() != 1 {
                return Err("unsupported shulker block-state properties".into());
            }
            Ok(format!("{kind}[facing={facing}]"))
        }
        _ => Err("unsupported Lootr block kind".into()),
    }
}
