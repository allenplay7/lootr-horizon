//! Resolve a saved Java 1.21.1 location through its section state palette.
use super::{Result, list, string};
use horizon_core::{nbt::Tag, position::BlockPos, storage::PackedStorage};
use std::collections::BTreeSet;

const SECTION_SIZE: usize = 4096;

pub(super) fn at(chunk: &Tag, [x, y, z]: [i32; 3]) -> Result<&Tag> {
    let section = section_index(chunk, y)?;
    let states = list(chunk, "sections")?[section]
        .get("block_states")
        .ok_or("missing block states")?;
    let palette = list(states, "palette")?;
    let storage = storage(states, palette.len())?;
    let index = index_at(storage.as_ref(), BlockPos::new(x, y, z).section_index())?;
    palette
        .get(index)
        .ok_or_else(|| "block-state index outside palette".into())
}

/// A palette entry alone does not prove a block exists. Only inspect cells
/// that actually reference a Lootr state. Return the first orphan per chunk
/// so a uniform corrupt section cannot flood an operator's report.
pub(super) fn first_orphan(
    chunk: &Tag,
    [cx, cz]: [i32; 2],
    entities: &BTreeSet<[i32; 3]>,
) -> Result<Option<[i32; 3]>> {
    first_unmatched(chunk, [cx, cz], entities, |state| {
        string(state, "Name").map(|name| name.starts_with("lootr:"))
    })
}

pub(super) fn first_unmatched_upgraded(
    chunk: &Tag,
    chunk_pos: [i32; 2],
    positions: &BTreeSet<[i32; 3]>,
) -> Result<Option<[i32; 3]>> {
    first_unmatched(chunk, chunk_pos, positions, |state| match state {
        // The pinned state codec uses a string when there are no properties.
        Tag::String(name) => Ok(name.to_string_lossy().starts_with("lootr:")),
        _ => string(state, "id").map(|name| name.starts_with("lootr:")),
    })
}

fn first_unmatched(
    chunk: &Tag,
    [cx, cz]: [i32; 2],
    positions: &BTreeSet<[i32; 3]>,
    is_lootr: impl Fn(&Tag) -> Result<bool>,
) -> Result<Option<[i32; 3]>> {
    if chunk.get("sections").is_none() {
        return Ok(None);
    }
    for section in list(chunk, "sections")? {
        let Some(states) = section.get("block_states") else {
            continue; // a Java section can contain lighting but no states
        };
        let palette = list(states, "palette")?;
        let lootr: Vec<bool> = palette.iter().map(&is_lootr).collect::<Result<_>>()?;
        if !lootr.contains(&true) {
            continue;
        }
        let Some(Tag::Byte(y)) = section.get("Y") else {
            return Err("invalid Lootr section height".into());
        };
        let x = cx.checked_mul(16).ok_or("Lootr chunk X is out of range")?;
        let z = cz.checked_mul(16).ok_or("Lootr chunk Z is out of range")?;
        let y = i32::from(*y) * 16;
        let packed = storage(states, palette.len())?;
        for cell in 0..SECTION_SIZE {
            let value = index_at(packed.as_ref(), cell)?;
            let is_lootr = lootr
                .get(value)
                .ok_or("block-state index outside palette")?;
            if *is_lootr {
                // The lowest four bits are X, then Z, then Y (Java Anvil).
                let pos = [
                    x + (cell & 15) as i32,
                    y + (cell >> 8) as i32,
                    z + ((cell >> 4) & 15) as i32,
                ];
                if !positions.contains(&pos) {
                    return Ok(Some(pos));
                }
            }
        }
    }
    Ok(None)
}

fn section_index(chunk: &Tag, y: i32) -> Result<usize> {
    let section_y = i8::try_from(y.div_euclid(16)).map_err(|_| "invalid saved section height")?;
    let mut sections = list(chunk, "sections")?
        .iter()
        .enumerate()
        .filter(|(_, s)| s.get("Y") == Some(&Tag::Byte(section_y)));
    let (index, _) = sections.next().ok_or("missing block-state section")?;
    if sections.next().is_some() {
        return Err("duplicate block-state sections".into());
    }
    Ok(index)
}

fn palette_bits(len: usize) -> u8 {
    (usize::BITS - (len - 1).leading_zeros()).max(4) as u8
}

fn storage(states: &Tag, len: usize) -> Result<Option<PackedStorage>> {
    match len {
        0 => Err("empty block-state palette".into()),
        1 => {
            if states.get("data").is_some() {
                return Err("unexpected data on uniform block-state palette".into());
            }
            Ok(None)
        }
        2..=SECTION_SIZE => {
            let Some(Tag::LongArray(data)) = states.get("data") else {
                return Err("nonuniform block-state palette is missing packed data".into());
            };
            PackedStorage::from_words(
                palette_bits(len),
                SECTION_SIZE,
                data.iter().map(|&n| n as u64).collect(),
            )
            .map(Some)
            .map_err(|e| format!("invalid block-state storage: {e}"))
        }
        _ => Err("oversized block-state palette".into()),
    }
}

fn index_at(storage: Option<&PackedStorage>, cell: usize) -> Result<usize> {
    storage.map_or(Ok(0), |packed| {
        packed
            .get(cell)
            .map(|n| n as usize)
            .map_err(|e| e.to_string())
    })
}

/// Strip the transient Java barrel property from a single verified block.
/// Other cells may share its source palette entry and must not change.
pub(super) fn normalize_barrel(chunk: &mut Tag, pos: [i32; 3]) -> Result<()> {
    let source = at(chunk, pos)?;
    upgraded_destination(source, "lootr:lootr_barrel")?;
    let mut updated = source.clone();
    let Some(Tag::Compound(properties)) = updated.get_mut("properties") else {
        return Err("missing upgraded barrel properties".into());
    };
    properties.remove(&"open".into());
    replace_cell(chunk, pos, updated)
}

fn replace_cell(chunk: &mut Tag, [x, y, z]: [i32; 3], replacement: Tag) -> Result<()> {
    let section = section_index(chunk, y)?;
    let Some(Tag::List(sections)) = chunk.get_mut("sections") else {
        return Err("missing section list".into());
    };
    let states = sections[section]
        .get_mut("block_states")
        .ok_or("missing block states")?;
    let mut palette = list(states, "palette")?.to_vec();
    let packed = storage(states, palette.len())?;
    let mut values = (0..SECTION_SIZE)
        .map(|i| {
            let value = index_at(packed.as_ref(), i)?;
            if value >= palette.len() {
                return Err("block-state index outside palette".into());
            }
            Ok(value)
        })
        .collect::<Result<Vec<_>>>()?;
    let cell = BlockPos::new(x, y, z).section_index();
    let old = values[cell];
    let next = if let Some(existing) = palette.iter().position(|entry| entry == &replacement) {
        existing
    } else if values.iter().filter(|&&i| i == old).count() == 1 {
        palette[old] = replacement;
        old
    } else {
        if palette.len() == SECTION_SIZE {
            return Err("no spare block-state palette entry".into());
        }
        palette.push(replacement);
        palette.len() - 1
    };
    values[cell] = next;
    let data = if palette.len() > 1 {
        let mut packed = PackedStorage::new(palette_bits(palette.len()), SECTION_SIZE)
            .map_err(|e| e.to_string())?;
        for (i, n) in values.into_iter().enumerate() {
            packed.set(i, n as u32).map_err(|e| e.to_string())?;
        }
        Some(Tag::LongArray(
            packed.words().iter().map(|&n| n as i64).collect(),
        ))
    } else {
        None
    };
    let Tag::Compound(fields) = states else {
        return Err("missing block-state compound".into());
    };
    fields.insert("palette".into(), Tag::List(palette));
    if let Some(data) = data {
        fields.insert("data".into(), data);
    } else {
        fields.remove(&"data".into());
    }
    Ok(())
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
            // No menu session survives a stopped save. Keep only the
            // durable facing. A newer host that supports `open` should
            // initialize it from its closed default, not Java's old value.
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
