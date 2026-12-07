//! Revalidate the world after a conversion or recovery block write.
use crate::api::{self, BlockEntityRef, LevelRef, Tag};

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
