//! Disposable check of which writes really participate in a host abort.
use super::{Expected, api, probe, rollback};
use api::{BlockUpdateFlags, Compound, LevelRef, ServerHost, Tag};

pub(super) const COMMAND: &str = "lootr-stocked-swap-abort";
const MARKER: &str = "Lootr Stocked Swap Abort Fixture";
const CHEST: &str = "minecraft:chest";
const SURROGATE: &str = "minecraft:stone";

#[derive(Debug, PartialEq, Eq)]
enum Receipt {
    Restored,
    ReplacementWithoutHolder,
    ReplacementWithHolder,
}

impl Receipt {
    fn message(&self) -> &'static str {
        match self {
            Self::Restored => "OBSERVED: abort restored the stocked chest and its full payload",
            Self::ReplacementWithoutHolder => {
                "OBSERVED: replacement survived abort and the stocked holder is absent"
            }
            Self::ReplacementWithHolder => {
                "OBSERVED: replacement survived abort but a holder still exists at that position"
            }
        }
    }
}

fn classify(
    observed_replacement_inside: bool,
    block_after: &str,
    holder_after: bool,
    exact_payload_after: bool,
) -> Result<Receipt, &'static str> {
    if !observed_replacement_inside {
        return Err("replacement was not observed inside the transaction");
    }
    match (block_after, holder_after, exact_payload_after) {
        (CHEST, true, true) => Ok(Receipt::Restored),
        (SURROGATE, false, false) => Ok(Receipt::ReplacementWithoutHolder),
        (SURROGATE, true, _) => Ok(Receipt::ReplacementWithHolder),
        _ => Err("abort left an unexpected or partially restored state"),
    }
}

fn fixture_payload(title: Option<&str>, viewers: Option<usize>, data: &Compound) -> bool {
    title == Some(MARKER)
        && viewers == Some(0)
        && data
            .iter()
            .all(|(key, value)| match key.to_string().as_deref() {
                Ok("Items" | "CustomName") => true,
                Ok("components") => {
                    matches!(value, Tag::Compound(components) if components.is_empty())
                }
                Ok("keepPacked") => value == &Tag::Byte(0),
                _ => false,
            })
        && matches!(data.get(&"Items".into()), Some(Tag::List(items)) if items.len() == 1)
}

pub(super) fn run(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
) -> Result<&'static str, String> {
    if probe(host, level, pos)? != Expected::VanillaControl {
        return Err("requires the ordinary fixture chest".into());
    }
    let entity = host
        .block_entity(level, pos)
        .ok_or("missing ordinary fixture holder")?;
    let original = entity.data(host).ok_or("unreadable fixture payload")?;
    let original_state = level
        .block_state(host, pos)
        .ok_or("unreadable fixture block state")?;
    if !fixture_payload(
        entity.name(host).as_deref(),
        entity.viewers(host).map(|viewers| viewers.len()),
        &original,
    ) {
        return Err("requires the exact named one-diamond fixture with no viewer".into());
    }
    let surrogate = host
        .block_state_id(SURROGATE)
        .ok_or("fixture replacement state unavailable")?;
    let mut cleared = original.clone();
    cleared.remove(&"Items".into());
    let clear = |host: &mut dyn ServerHost| {
        entity.replace_data(host, cleared.clone()) == Ok(true)
            && entity.data(host).is_some_and(|data| {
                data.get(&"Items".into())
                    .is_none_or(|items| matches!(items, Tag::List(list) if list.is_empty()))
            })
    };
    // Positive control: the API's ordinary saved-data journal must work.
    if !rollback::observe_aborted(host, |host, _| clear(host))
        || entity.data(host).as_ref() != Some(&original)
        || level.block_state(host, pos) != Some(original_state)
    {
        return Err("saved-data-only abort did not exactly restore the fixture".into());
    }
    let (cleared, replaced) = rollback::observe_aborted(host, |host, _| {
        if !clear(host) {
            return (false, false);
        }
        let flags = BlockUpdateFlags::CLIENTS | BlockUpdateFlags::SKIP_BLOCK_ENTITY_SIDE_EFFECTS;
        let set = level.set_block(host, pos, surrogate, flags) == Ok(true);
        let visible = level
            .block(host, pos)
            .is_some_and(|block| block.id(host) == SURROGATE);
        (true, set && visible)
    });
    if !cleared {
        return Err("could not remove the single fixture item before replacement".into());
    }
    let block = level
        .block(host, pos)
        .ok_or("no readable block after abort")?;
    let holder = host.block_entity(level, pos);
    let receipt = classify(
        replaced,
        &block.id(host),
        holder.is_some(),
        level.block_state(host, pos) == Some(original_state)
            && holder.and_then(|entity| entity.data(host)).as_ref() == Some(&original),
    )?;
    Ok(receipt.message())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refused_swap_or_partial_restore_is_not_a_receipt() {
        assert!(classify(false, CHEST, true, true).is_err());
        assert!(classify(true, CHEST, true, false).is_err());
        assert!(classify(true, "minecraft:air", false, false).is_err());
        assert_eq!(classify(true, CHEST, true, true), Ok(Receipt::Restored));
        assert_eq!(
            classify(true, SURROGATE, false, false),
            Ok(Receipt::ReplacementWithoutHolder)
        );
        assert_eq!(
            classify(true, SURROGATE, true, false),
            Ok(Receipt::ReplacementWithHolder)
        );
    }

    #[test]
    fn only_the_named_empty_viewer_fixture_payload_is_eligible() {
        let mut data = Compound::new();
        data.insert(
            "Items".into(),
            Tag::List(vec![Tag::Compound(Compound::new())]),
        );
        data.insert("CustomName".into(), Tag::String(MARKER.into()));
        assert!(fixture_payload(Some(MARKER), Some(0), &data));
        assert!(!fixture_payload(Some(MARKER), Some(1), &data));
        assert!(!fixture_payload(Some(MARKER), None, &data));
        assert!(!fixture_payload(Some("Someone's chest"), Some(0), &data));
        data.insert("components".into(), Tag::Compound(Compound::new()));
        data.insert("keepPacked".into(), Tag::Byte(0));
        assert!(fixture_payload(Some(MARKER), Some(0), &data));
        data.insert("keepPacked".into(), Tag::Byte(1));
        assert!(!fixture_payload(Some(MARKER), Some(0), &data));
        data.insert("keepPacked".into(), Tag::Byte(0));
        data.insert(
            "components".into(),
            Tag::compound([("fixture:unknown", Tag::Int(1))]),
        );
        assert!(!fixture_payload(Some(MARKER), Some(0), &data));
        data.insert("components".into(), Tag::Compound(Compound::new()));
        data.insert(
            "LootTable".into(),
            Tag::String("minecraft:chests/simple_dungeon".into()),
        );
        assert!(!fixture_payload(Some(MARKER), Some(0), &data));
    }
}
