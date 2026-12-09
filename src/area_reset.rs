use crate::api::{Compound, HostTransaction, LevelRef, ServerHost};
use crate::{BARREL, CHEST, Container, SHULKER, TRAPPED_CHEST, storage};

pub(super) const MAX_CELLS: i64 = 4096;
const MAX_CLAIMS: usize = 32;

pub(super) struct Area {
    min: [i32; 3],
    max: [i32; 3],
}

impl Area {
    pub(super) fn new(a: [i32; 3], b: [i32; 3]) -> Option<Self> {
        let min = std::array::from_fn(|i| a[i].min(b[i]));
        let max = std::array::from_fn(|i| a[i].max(b[i]));
        (0..3).try_fold(1, |volume, i| {
            let width = i64::from(max[i]) - i64::from(min[i]) + 1;
            (width <= MAX_CELLS && width * volume <= MAX_CELLS).then_some(width * volume)
        })?;
        Some(Self { min, max })
    }

    pub(super) fn positions(&self) -> impl Iterator<Item = [i32; 3]> + '_ {
        (self.min[0]..=self.max[0]).flat_map(move |x| {
            (self.min[1]..=self.max[1])
                .flat_map(move |y| (self.min[2]..=self.max[2]).map(move |z| [x, y, z]))
        })
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Refusal {
    TooMany,
    Inspect([i32; 3]),
    Save([i32; 3]),
}

impl Refusal {
    pub(super) fn message(&self) -> String {
        match *self {
            Self::TooMany => {
                format!("Reset-area is limited to {MAX_CLAIMS} matching claims. No claims changed.")
            }
            Self::Inspect([x, y, z]) => {
                format!("Reset-area cannot inspect {x} {y} {z}. No claims changed.")
            }
            Self::Save([x, y, z]) => {
                format!("Reset-area could not save {x} {y} {z}. No claims changed.")
            }
        }
    }
}

fn plan<T>(
    area: &Area,
    mut inspect: impl FnMut([i32; 3]) -> Result<Option<T>, ()>,
) -> Result<Vec<T>, Refusal> {
    let mut targets = Vec::new();
    for pos in area.positions() {
        if let Some(found) = inspect(pos).map_err(|_| Refusal::Inspect(pos))? {
            if targets.len() == MAX_CLAIMS {
                return Err(Refusal::TooMany);
            }
            targets.push(found);
        }
    }
    Ok(targets)
}

fn target(
    host: &dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    owner: u128,
) -> Result<Option<(Container, Compound)>, ()> {
    if !level.is_loaded(host, pos) {
        return Err(());
    }
    let block = level.block(host, pos).ok_or(())?.id(host);
    if !matches!(block.as_str(), CHEST | TRAPPED_CHEST | BARREL | SHULKER) {
        return Ok(None);
    }
    let entity = host.block_entity(level, pos).ok_or(())?;
    let data = entity.data(host).ok_or(())?;
    Ok(storage::resettable_claim(host, &data, owner)
        .map_err(|_| ())?
        .then_some((Container { entity, level, pos }, data)))
}

pub(super) fn run(
    host: &mut dyn ServerHost,
    level: LevelRef,
    area: &Area,
    owner: u128,
    preview: bool,
) -> Result<Vec<Container>, Refusal> {
    let targets = plan(area, |pos| {
        Ok(target(host, level, pos, owner)?.map(|(holder, _)| holder))
    })?;
    if !preview && !targets.is_empty() {
        // Only storage writes join the host journal. No menu or block effects
        // can be emitted before all writes have succeeded.
        host.transaction(|host, _| {
            for &holder in &targets {
                let rejected = Refusal::Save(holder.pos);
                let Some((current, mut data)) = target(host, level, holder.pos, owner)
                    .map_err(|_| Refusal::Save(holder.pos))?
                else {
                    return Err(rejected);
                };
                if holder != current
                    || storage::reset_owned_claim(host, &mut data, owner)
                        != storage::TargetedReset::Removed
                {
                    return Err(rejected);
                }
                storage::replace(host, holder.entity, data)
                    .map_err(|_| Refusal::Save(holder.pos))?;
            }
            Ok(())
        })?;
    }
    Ok(targets)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_inclusive_bounds_without_overflow() {
        let a = Area::new([3, 0, 1], [2, 0, 0]).unwrap();
        assert_eq!(
            a.positions().collect::<Vec<_>>(),
            [[2, 0, 0], [2, 0, 1], [3, 0, 0], [3, 0, 1]]
        );
        assert!(Area::new([i32::MIN; 3], [i32::MAX; 3]).is_none());
        assert_eq!(
            Area::new([i32::MAX; 3], [i32::MAX; 3])
                .unwrap()
                .positions()
                .count(),
            1
        );
        assert!(Area::new([0; 3], [15; 3]).is_some());
        assert!(Area::new([0; 3], [15, 15, 16]).is_none());
    }

    #[test]
    fn no_plan_escapes_a_late_unreadable_target_or_the_write_cap() {
        let a = Area::new([0; 3], [33, 0, 0]).unwrap();
        assert_eq!(
            plan(&a, |pos| match pos[0] {
                0 => Ok(Some(pos)),
                30 => Err(()),
                _ => Ok(None),
            }),
            Err(Refusal::Inspect([30, 0, 0]))
        );
        assert_eq!(plan(&a, |pos| Ok(Some(pos))), Err(Refusal::TooMany));
        assert_eq!(
            plan(&a, |pos| Ok((pos[0] < 32).then_some(pos)))
                .unwrap()
                .len(),
            32
        );
    }

    #[test]
    fn planning_only_validates_the_selected_owner_and_preserves_all_data() {
        use crate::api::{Tag, testing::FakeHost};

        let host = FakeHost::new();
        let area = Area::new([0; 3], [1, 0, 0]).unwrap();
        let selected = "lootr_player_00000000000000000000000000000001";
        let neighbor = "lootr_player_00000000000000000000000000000002";
        let mut first = Compound::new();
        storage::set_inventory(&host, &mut first, 1, &[]).unwrap();
        first.insert(neighbor.into(), Tag::Int(42));
        let mut records = [first, Compound::from([(selected.into(), Tag::Int(99))])];
        let before = records.clone();
        let preview = |records: &[Compound; 2]| {
            plan(&area, |pos| {
                storage::resettable_claim(&host, &records[pos[0] as usize], 1)
                    .map(|present| present.then_some(pos))
                    .map_err(|_| ())
            })
        };
        assert_eq!(preview(&records), Err(Refusal::Inspect([1, 0, 0])));
        assert_eq!(records, before);
        records[1].remove(&selected.into());
        let repaired = records.clone();
        assert_eq!(preview(&records), Ok(vec![[0; 3]]));
        assert_eq!(records, repaired);
    }
}
