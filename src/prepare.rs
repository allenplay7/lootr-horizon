use crate::api::{Compound, LevelRef, ServerHost};
use crate::{BARREL, CHEST, SHULKER, Settings, TRAPPED_CHEST, area_reset::Area, storage};

const MAX_PREPARES: usize = 32;
const PREVIEW_POSITIONS: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cell {
    Ready(&'static str),
    Refused(&'static str),
    Lootr,
    Other,
    Unavailable,
}

fn vanilla_candidate(block: &str, type_: Option<&str>) -> Cell {
    match block {
        CHEST | TRAPPED_CHEST | BARREL | SHULKER => Cell::Lootr,
        "minecraft:chest" | "minecraft:trapped_chest" if type_ != Some("single") => {
            Cell::Refused("Prepare requires an unpaired chest.")
        }
        "minecraft:chest"
        | "minecraft:trapped_chest"
        | "minecraft:barrel"
        | "minecraft:shulker_box" => Cell::Ready(crate::replacement(block).unwrap()),
        _ => Cell::Other,
    }
}

fn validate(
    data: &Compound,
    kind: &str,
    pos: [i32; 3],
    dimension: &str,
    settings: &Settings,
) -> Result<(), &'static str> {
    if storage::portable_conversion_title(data, kind, pos, true).is_err() {
        return Err("Prepare will not replace shared items, custom data, or malformed metadata.");
    }
    let table = storage::table(data, "LootTable")
        .ok_or("Prepare requires an unopened vanilla loot table.")?;
    settings
        .allows_conversion(dimension, &table)
        .then_some(())
        .ok_or("Lootr conversion filters exclude this container.")
}

fn inspect(host: &dyn ServerHost, level: LevelRef, pos: [i32; 3], settings: &Settings) -> Cell {
    if !level.is_loaded(host, pos) {
        return Cell::Unavailable;
    }
    let Some(block) = level.block(host, pos).map(|state| state.id(host)) else {
        return Cell::Unavailable;
    };
    let type_ = if matches!(
        block.as_str(),
        "minecraft:chest" | "minecraft:trapped_chest"
    ) {
        level.block_property(host, pos, "type")
    } else {
        None
    };
    match vanilla_candidate(&block, type_.as_deref()) {
        Cell::Ready(target) => {
            let Some(data) = host
                .block_entity(level, pos)
                .and_then(|entity| entity.data(host))
            else {
                return Cell::Unavailable;
            };
            if let Err(reason) = validate(
                &data,
                crate::vanilla_entity_kind(target).unwrap(),
                pos,
                level.dimension_id(),
                settings,
            ) {
                return Cell::Refused(reason);
            }
            if crate::conversion_state(host, level, pos, target).is_none() {
                return Cell::Refused("The replacement state or lid clearance is unavailable.");
            }
            Cell::Ready(target)
        }
        other => other,
    }
}

pub(super) fn one(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    settings: &Settings,
) -> Result<(), &'static str> {
    match inspect(host, level, pos, settings) {
        Cell::Ready(target) => crate::convert(host, level, pos, target, settings)
            .map(|_| ())
            .ok_or("Lootr could not prepare the target block."),
        Cell::Refused(reason) => Err(reason),
        Cell::Lootr => Err("The target is already a Lootr container."),
        Cell::Other => Err("Prepare requires a supported vanilla container."),
        Cell::Unavailable => Err("Prepare requires a loaded, readable position."),
    }
}

#[derive(Default)]
struct Preview {
    ready: usize,
    ineligible: usize,
    lootr: usize,
    other: usize,
    unavailable: usize,
    targets: Vec<[i32; 3]>,
}

fn preview(area: &Area, mut inspect: impl FnMut([i32; 3]) -> Cell) -> Preview {
    let mut p = Preview::default();
    for pos in area.positions() {
        match inspect(pos) {
            Cell::Ready(_) => {
                p.ready += 1;
                if p.targets.len() < MAX_PREPARES {
                    p.targets.push(pos);
                }
            }
            Cell::Refused(_) => p.ineligible += 1,
            Cell::Lootr => p.lootr += 1,
            Cell::Other => p.other += 1,
            Cell::Unavailable => p.unavailable += 1,
        }
    }
    p
}

pub(super) fn region(
    host: &mut dyn ServerHost,
    level: LevelRef,
    area: &Area,
    settings: &Settings,
    read_only: bool,
) -> String {
    let p = preview(area, |pos| inspect(host, level, pos, settings));
    let dimension = level.dimension_id();
    if read_only {
        let mut out = format!(
            "Lootr area in {dimension}: {} ready, {} ineligible vanilla containers, {} already Lootr, {} other, {} unavailable. No blocks changed.",
            p.ready, p.ineligible, p.lootr, p.other, p.unavailable
        );
        if !p.targets.is_empty() {
            let list = p
                .targets
                .iter()
                .take(PREVIEW_POSITIONS)
                .map(|[x, y, z]| format!("{x} {y} {z}"))
                .collect::<Vec<_>>()
                .join(" | ");
            out.push_str(&format!(" Prepare candidates: {list}."));
            if p.ready > PREVIEW_POSITIONS {
                out.push_str(" Only the first eight are listed.");
            }
        }
        return out;
    }
    if p.unavailable != 0 {
        return format!(
            "Prepare-area requires all positions to be available ({} unavailable). No blocks changed.",
            p.unavailable
        );
    }
    if p.ready > MAX_PREPARES {
        return format!(
            "Prepare-area is limited to {MAX_PREPARES} ready containers ({} ready). No blocks changed.",
            p.ready
        );
    }
    // A host transaction journals saved data, not block states. Each holder
    // is revalidated separately. Stop on failure and report partial progress.
    for (prepared, &pos) in p.targets.iter().enumerate() {
        if let Err(reason) = one(host, level, pos, settings) {
            let [x, y, z] = pos;
            return format!(
                "Prepare-area stopped at {dimension} {x} {y} {z} after preparing {prepared} of {} candidates. {reason} Later targets were not attempted.",
                p.ready
            );
        }
    }
    format!(
        "Prepared {} Lootr containers in {dimension}. Skipped {} ineligible vanilla containers, {} already Lootr and {} other. No claims were created.",
        p.ready, p.ineligible, p.lootr, p.other
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::Tag;

    #[test]
    fn preparation_only_selects_supported_unpaired_vanilla_blocks() {
        assert_eq!(vanilla_candidate(CHEST, None), Cell::Lootr);
        assert_eq!(
            vanilla_candidate("minecraft:purple_shulker_box", None),
            Cell::Other
        );
        assert_eq!(
            vanilla_candidate("minecraft:chest", Some("single")),
            Cell::Ready(CHEST)
        );
        for half in [None, Some("right"), Some("left")] {
            assert!(matches!(
                vanilla_candidate("minecraft:trapped_chest", half),
                Cell::Refused(_)
            ));
        }
    }

    #[test]
    fn preparation_accepts_literal_title_not_structured_or_unknown_metadata() {
        let settings = Settings::default();
        let mut data = Compound::from([
            (
                "LootTable".into(),
                Tag::String("lootr_qa:chests/sample".into()),
            ),
            ("LootTableSeed".into(), Tag::Long(-555)),
            ("CustomName".into(), Tag::String("Survey cache — Δ".into())),
        ]);
        let validate = |data: &Compound| {
            validate(
                data,
                "minecraft:chest",
                [0; 3],
                "minecraft:overworld",
                &settings,
            )
        };
        assert_eq!(validate(&data), Ok(()));
        data.insert(
            "CustomName".into(),
            Tag::compound([
                ("text", Tag::String("Styled".into())),
                ("color", Tag::String("aqua".into())),
            ]),
        );
        assert!(validate(&data).is_err());
        data.remove(&"CustomName".into());
        data.insert("Lock".into(), Tag::String("key".into()));
        assert!(validate(&data).is_err());
    }

    #[test]
    fn preview_counts_all_targets_and_bounds_the_work_list() {
        let area = Area::new([34, 0, 0], [0; 3]).unwrap();
        let p = preview(&area, |[x, ..]| match x {
            33 => Cell::Unavailable,
            34 => Cell::Lootr,
            _ => Cell::Ready(BARREL),
        });
        assert_eq!((p.ready, p.unavailable, p.lootr), (33, 1, 1));
        assert_eq!(p.targets.len(), 32);
        assert_eq!(p.targets[31], [31, 0, 0]);
    }
}
