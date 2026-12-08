//! Revalidate the world after a conversion or recovery block write.
use crate::api::{self, BlockEntityRef, LevelRef, Tag};
use std::collections::{HashMap, hash_map::Entry};
use std::sync::Mutex;

type Site = (&'static str, [i32; 3]);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Witness {
    Waiting,
    Exact,
    Contested,
}

struct Write {
    old: api::BlockState,
    new: api::BlockState,
    witness: Witness,
}

#[derive(Default)]
pub(crate) struct Writes(Mutex<HashMap<Site, Write>>);

impl Writes {
    pub(crate) fn begin(
        &self,
        dimension: &'static str,
        pos: [i32; 3],
        old: api::BlockState,
        new: api::BlockState,
    ) -> Option<WriteGuard<'_>> {
        let site = (dimension, pos);
        let mut writes = self.0.lock().unwrap();
        let Entry::Vacant(entry) = writes.entry(site) else {
            return None;
        };
        entry.insert(Write {
            old,
            new,
            witness: Witness::Waiting,
        });
        Some(WriteGuard { writes: self, site })
    }

    pub(crate) fn observe(&self, event: &api::BlockChangedEvent) {
        let site = (
            event.dimension.key().id(),
            [event.pos.x, event.pos.y, event.pos.z],
        );
        if let Some(write) = self.0.lock().unwrap().get_mut(&site) {
            write.witness = if write.witness == Witness::Waiting
                && event.old == write.old
                && event.new == write.new
            {
                Witness::Exact
            } else {
                Witness::Contested
            };
        }
    }
}

pub(crate) struct WriteGuard<'a> {
    writes: &'a Writes,
    site: Site,
}

impl WriteGuard<'_> {
    pub(crate) fn uncontested(&self) -> bool {
        self.writes
            .0
            .lock()
            .unwrap()
            .get(&self.site)
            .is_some_and(|write| write.witness != Witness::Contested)
    }
}

impl Drop for WriteGuard<'_> {
    fn drop(&mut self) {
        self.writes.0.lock().unwrap().remove(&self.site);
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Placement<E> {
    Fresh(E),
    Missing,
    Superseded,
}

fn classify_placement<E>(
    state_matches: bool,
    expected_kind: &str,
    occupant: Option<(E, Option<&str>, Option<&api::Compound>)>,
) -> Placement<E> {
    if !state_matches {
        return Placement::Superseded;
    }
    let Some((entity, kind, data)) = occupant else {
        return Placement::Missing;
    };
    // Accept only factory defaults. A callback may have installed a new
    // table, an existing claim or data belonging to another mod in this cell.
    let fresh = data.is_some_and(|data| {
        data.iter()
            .all(|(field, value)| match field.to_string_lossy().as_str() {
                "Items" => matches!(value, Tag::List(items) if items.is_empty()),
                "components" => matches!(value, Tag::Compound(parts) if parts.is_empty()),
                "keepPacked" => matches!(value, Tag::Byte(0)),
                _ => false,
            })
    });
    if kind == Some(expected_kind) && fresh {
        Placement::Fresh(entity)
    } else {
        Placement::Superseded
    }
}

pub(crate) fn inspect(
    host: &dyn api::Host,
    level: LevelRef,
    pos: [i32; 3],
    state: api::BlockState,
    kind: &str,
) -> Placement<BlockEntityRef> {
    let state_matches = level.block_state(host, pos) == Some(state);
    let entity = state_matches
        .then(|| host.block_entity(level, pos))
        .flatten();
    let actual_kind = entity
        .and_then(|entity| entity.kind(host))
        .map(|key| key.id(host));
    let data = entity.and_then(|entity| entity.data(host));
    classify_placement(
        state_matches,
        kind,
        entity.map(|entity| (entity, actual_kind.as_deref(), data.as_ref())),
    )
}

#[cfg(test)]
#[test]
fn conversion_handoff_refuses_superseded_state_and_nonpristine_holders() {
    use crate::{LOOTR_BLOCK_ENTITY, storage};
    let empty = api::Compound::new();
    let vanilla_defaults = api::Compound::from([
        ("Items".into(), Tag::List(Vec::new())),
        ("components".into(), Tag::Compound(api::Compound::new())),
    ]);
    let incumbent = api::Compound::from([
        (
            storage::TABLE.into(),
            Tag::String("lootr_qa:chests/sample".into()),
        ),
        (
            "lootr_player_00000000000000000000000000000001".into(),
            Tag::Compound(api::Compound::new()),
        ),
    ]);
    let ordinary_stock = api::Compound::from([(
        "Items".into(),
        Tag::List(vec![Tag::Compound(api::Compound::new())]),
    )]);
    let original_kind = "minecraft:chest";

    assert_eq!(
        classify_placement(
            true,
            LOOTR_BLOCK_ENTITY,
            Some((1, Some(LOOTR_BLOCK_ENTITY), Some(&empty)))
        ),
        Placement::Fresh(1)
    );
    assert_eq!(
        classify_placement(
            true,
            original_kind,
            Some((2, Some(original_kind), Some(&vanilla_defaults)))
        ),
        Placement::Fresh(2)
    );
    assert_eq!(
        classify_placement::<u64>(true, LOOTR_BLOCK_ENTITY, None),
        Placement::Missing
    );
    assert_eq!(
        classify_placement::<u64>(false, LOOTR_BLOCK_ENTITY, None),
        Placement::Superseded
    );
    for (state_matches, expected, observed, data) in [
        (
            false,
            LOOTR_BLOCK_ENTITY,
            Some(LOOTR_BLOCK_ENTITY),
            Some(&empty),
        ),
        (
            true,
            LOOTR_BLOCK_ENTITY,
            Some("fixture:foreign"),
            Some(&empty),
        ),
        (
            true,
            LOOTR_BLOCK_ENTITY,
            Some(LOOTR_BLOCK_ENTITY),
            Some(&incumbent),
        ),
        (true, LOOTR_BLOCK_ENTITY, None, Some(&empty)),
        (true, LOOTR_BLOCK_ENTITY, Some(LOOTR_BLOCK_ENTITY), None),
        (
            false,
            original_kind,
            Some(original_kind),
            Some(&vanilla_defaults),
        ),
        (
            true,
            original_kind,
            Some(original_kind),
            Some(&ordinary_stock),
        ),
    ] {
        assert_eq!(
            classify_placement(state_matches, expected, Some((3, observed, data))),
            Placement::Superseded
        );
    }
}

#[cfg(test)]
#[test]
fn the_same_state_and_empty_data_do_not_hide_an_observed_intervening_write() {
    fn state(slot: u32) -> api::BlockState {
        api::BlockState::from(api::BlockStateRecord::new(
            api::__private::parts_installation::block_key(slot),
            0,
        ))
    }
    let [vanilla, lootr, intervening] = [state(1), state(2), state(3)];
    let world = api::LevelDimension::Overworld;
    let nether = api::LevelDimension::Nether;
    let pos = [3, 64, 9];
    let neighbor = [4, 64, 9];
    let writes = Writes::default();
    let event = |dimension, [x, y, z]: [i32; 3], old, new| {
        writes.observe(&api::BlockChangedEvent {
            dimension,
            pos: api::BlockPos::new(x, y, z),
            old,
            new,
        });
    };
    let write = writes.begin(world.key().id(), pos, vanilla, lootr).unwrap();
    assert!(
        writes
            .begin(world.key().id(), pos, vanilla, lootr)
            .is_none()
    );
    event(world, pos, vanilla, lootr);
    event(world, neighbor, lootr, intervening);
    event(nether, pos, lootr, intervening);
    assert!(write.uncontested());
    event(world, pos, lootr, intervening);
    event(world, pos, intervening, lootr);
    let data = api::Compound::new();
    assert_eq!(
        classify_placement(
            true,
            "lootr:personal_loot",
            Some((77, Some("lootr:personal_loot"), Some(&data)))
        ),
        Placement::Fresh(77),
        "the final state and factory-empty data alone cannot detect the replacement"
    );
    assert!(!write.uncontested());
    drop(write);

    let recovery = writes.begin(world.key().id(), pos, lootr, vanilla).unwrap();
    assert!(
        recovery.uncontested(),
        "no observation preserves the pinned occupant check"
    );
    event(world, pos, lootr, vanilla);
    assert!(
        recovery.uncontested(),
        "the clean recovery writes exactly once"
    );
    event(world, pos, vanilla, intervening);
    event(world, pos, intervening, vanilla);
    assert!(!recovery.uncontested());
    drop(recovery);
    let wrong_first = writes.begin(world.key().id(), pos, vanilla, lootr).unwrap();
    event(world, pos, intervening, lootr);
    assert!(!wrong_first.uncontested());
}
