use crate::api::{BlockEntityRef, Compound, Host, Identifier, ItemStack, ServerHost, Tag};
use std::collections::BTreeSet;

pub const TABLE: &str = "lootr_table";
const TABLE_SEED: &str = "lootr_table_seed";
pub const TITLE: &str = "lootr_title";
pub const SLOTS: usize = 27;
const PLAYER_PREFIX: &str = "lootr_player_";
const CLAIM_PAGE_SIZE: usize = 8;

pub fn table(data: &Compound, field: &str) -> Option<String> {
    let Tag::String(value) = data.get(&field.into())? else {
        return None;
    };
    let value = value.to_string_lossy();
    let id = Identifier::parse(&value).ok()?;
    Some(id.to_string())
}

/// Permit only metadata that remains meaningful after swapping the block
/// type. The new entity gets the pending table, typed seed and optional plain
/// title; it does not inherit vanilla or mod-specific payload fields.
pub(super) fn portable_conversion_title(
    data: &Compound,
    expected_kind: &str,
    pos: [i32; 3],
    allow_literal_title: bool,
) -> Result<Option<String>, ()> {
    let mut title = None;
    for (key, value) in data {
        match (key.to_string().map_err(|_| ())?.as_str(), value) {
            ("LootTable", Tag::String(_)) | ("LootTableSeed", Tag::Long(_)) => {}
            ("Items", Tag::List(items)) if items.is_empty() => {}
            ("id", Tag::String(id)) if id.0.iter().copied().eq(expected_kind.encode_utf16()) => {}
            ("x", Tag::Int(x)) if *x == pos[0] => {}
            ("y", Tag::Int(y)) if *y == pos[1] => {}
            ("z", Tag::Int(z)) if *z == pos[2] => {}
            ("keepPacked", Tag::Byte(0)) => {}
            ("components", Tag::Compound(components)) if components.is_empty() => {}
            // A string is the lossless literal representation. The host's
            // display-name accessor would also flatten styled or translatable text.
            ("CustomName", Tag::String(name)) if allow_literal_title => {
                title = Some(name.to_string().map_err(|_| ())?);
            }
            _ => return Err(()),
        }
    }
    Ok(title)
}

pub fn initialize(
    host: &mut dyn ServerHost,
    entity: BlockEntityRef,
    table: &str,
    title: Option<&str>,
    original: &Compound,
) -> Result<(), ()> {
    entity
        .merge_data(host, initial_data(table, title, original))
        .map_err(|_| ())?
        .then_some(())
        .ok_or(())
}

pub fn without_pending_loot(original: &Compound) -> Compound {
    let mut detached = original.clone();
    detached.remove(&"LootTable".into());
    detached.remove(&"LootTableSeed".into());
    detached
}

fn initial_data(table: &str, title: Option<&str>, original: &Compound) -> Compound {
    let mut data = Compound::new();
    data.insert(TABLE.into(), Tag::String(table.into()));
    if let Some(title) = title {
        data.insert(TITLE.into(), Tag::String(title.into()));
    }
    // Preserve the vanilla signed seed verbatim for future host API support.
    // The current host cannot use this metadata when it rolls the table.
    if let Some(Tag::Long(seed)) = original.get(&"LootTableSeed".into()) {
        data.insert(TABLE_SEED.into(), Tag::Long(*seed));
    }
    data
}

fn player_key(player: u128) -> String {
    format!("{PLAYER_PREFIX}{player:032x}")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TargetedReset {
    Missing,
    AmbiguousOwner,
    Unreadable,
    Removed,
}

/// Validate only the requested owner's record before deleting it. The SDK
/// stack reader tolerates missing counts and unknown top-level fields, which
/// is not sufficient grounds for discarding saved data and granting a refill.
pub(crate) fn reset_owned_claim(
    host: &dyn Host,
    data: &mut Compound,
    player: u128,
) -> TargetedReset {
    match resettable_claim(host, data, player) {
        Ok(false) => TargetedReset::Missing,
        Ok(true) => {
            data.remove(&player_key(player).as_str().into());
            TargetedReset::Removed
        }
        Err(problem) => problem,
    }
}

pub(super) fn resettable_claim(
    host: &dyn Host,
    data: &Compound,
    player: u128,
) -> Result<bool, TargetedReset> {
    let key = player_key(player);
    if has_owner_alias(data, &key) {
        return Err(TargetedReset::AmbiguousOwner);
    }
    match data.get(&key.as_str().into()) {
        None => Ok(false),
        Some(Tag::Compound(inventory)) if decode(host, inventory).is_ok() => Ok(true),
        _ => Err(TargetedReset::Unreadable),
    }
}

pub fn claimed_players(data: &Compound) -> usize {
    data.keys()
        .filter(|name| {
            name.to_string_lossy()
                .strip_prefix(PLAYER_PREFIX)
                .is_some_and(|id| id.len() == 32 && id.bytes().all(|byte| byte.is_ascii_hexdigit()))
        })
        .count()
}

pub fn has_inventory(data: &Compound, player: u128) -> bool {
    data.contains_key(&player_key(player).as_str().into())
}

pub(super) fn claim_status(data: &Compound, uuid: u128) -> &'static str {
    let key = player_key(uuid);
    if has_owner_alias(data, &key) {
        return "The saved Lootr owner key is ambiguous.";
    }
    match data.get(&key.as_str().into()) {
        Some(Tag::Compound(_)) => "That UUID has a saved Lootr claim.",
        Some(_) => "That UUID has an unreadable saved Lootr claim marker.",
        None => "That UUID does not have a saved Lootr claim.",
    }
}

pub(super) struct ClaimPage {
    pub total: usize,
    pub owners: Vec<u128>,
    pub has_more: bool,
}

/// Read only canonical compound markers. Slot data is not interpreted.
/// Keep one page and one lookahead, regardless of the holder's owner count.
pub(super) fn claim_page(data: &Compound, after: Option<u128>) -> ClaimPage {
    let mut total = 0;
    let mut owners = BTreeSet::new();
    for (key, value) in data {
        if !matches!(value, Tag::Compound(_)) {
            continue;
        }
        let Ok(key) = key.to_string() else { continue };
        let Some(id) = key.strip_prefix(PLAYER_PREFIX) else {
            continue;
        };
        if id.len() != 32
            || !id
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        {
            continue;
        }
        let Ok(uuid) = u128::from_str_radix(id, 16) else {
            continue;
        };
        total += 1;
        if after.is_none_or(|cursor| uuid > cursor) {
            owners.insert(uuid);
            if owners.len() > CLAIM_PAGE_SIZE + 1 {
                owners.pop_last();
            }
        }
    }
    ClaimPage {
        total,
        has_more: owners.len() > CLAIM_PAGE_SIZE,
        owners: owners.into_iter().take(CLAIM_PAGE_SIZE).collect(),
    }
}

/// An ambiguous or unreadable owner record is not evidence of an unopened claim.
pub(crate) fn unclaimed_for_cue(data: &Compound, player: u128) -> bool {
    let key = player_key(player);
    !data.contains_key(&key.as_str().into()) && !has_owner_alias(data, &key)
}

fn has_owner_alias(data: &Compound, key: &str) -> bool {
    if !key.as_bytes()[PLAYER_PREFIX.len()..]
        .iter()
        .any(u8::is_ascii_alphabetic)
    {
        return false;
    }
    data.keys().any(|name| {
        name.0.len() == key.len()
            && name
                .0
                .iter()
                .zip(key.bytes())
                .enumerate()
                .all(|(index, (&saved, expected))| {
                    saved == u16::from(expected)
                        || (index >= PLAYER_PREFIX.len()
                            && saved == u16::from(expected.to_ascii_uppercase()))
                })
            && name.0.iter().copied().ne(key.encode_utf16())
    })
}

pub(super) fn decode(host: &dyn Host, inventory: &Compound) -> Result<Vec<Option<ItemStack>>, ()> {
    let mut slots = vec![None; SLOTS];
    for (key, value) in inventory {
        let key = key.to_string_lossy();
        let slot = key.parse::<usize>().map_err(|_| ())?;
        if slot >= SLOTS || slot.to_string() != key {
            return Err(());
        }
        let Tag::Compound(stack) = value else {
            return Err(());
        };
        if !stack.keys().all(|field| {
            matches!(
                field.to_string_lossy().as_str(),
                "id" | "count" | "components"
            )
        }) || !matches!(stack.get(&"id".into()), Some(Tag::String(id)) if id.to_string().is_ok())
            || !stack.contains_key(&"count".into())
        {
            return Err(());
        }
        slots[slot] = Some(ItemStack::from_nbt(host, stack).ok_or(())?);
    }
    Ok(slots)
}

pub fn clear_inventories(data: &mut Compound) {
    data.retain(|name, _| {
        !name
            .to_string_lossy()
            .strip_prefix(PLAYER_PREFIX)
            .is_some_and(|id| id.len() == 32 && id.bytes().all(|byte| byte.is_ascii_hexdigit()))
    });
}

pub(super) fn claims_are_readable(host: &dyn Host, data: &Compound) -> bool {
    data.iter().all(|(key, value)| {
        let key = key.to_string_lossy();
        let Some(id) = key.strip_prefix(PLAYER_PREFIX) else {
            return true;
        };
        if id.len() != 32
            || !id
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        {
            return false;
        }
        matches!(value, Tag::Compound(slots) if decode(host, slots).is_ok())
    })
}

/// An absent claim may roll loot. An unreadable or aliased claim may not.
pub(crate) fn load_inventory(
    host: &dyn Host,
    data: &Compound,
    player: u128,
) -> Result<Option<Vec<Option<ItemStack>>>, ()> {
    claim_record(data, player)?
        .map(|record| decode(host, record))
        .transpose()
}

pub(super) fn claim_record(data: &Compound, player: u128) -> Result<Option<&Compound>, ()> {
    let key = player_key(player);
    if has_owner_alias(data, &key) {
        return Err(());
    }
    match data.get(&key.as_str().into()) {
        None => Ok(None),
        Some(Tag::Compound(inventory)) => Ok(Some(inventory)),
        Some(_) => Err(()),
    }
}

pub fn read_inventory(
    host: &dyn Host,
    data: &Compound,
    player: u128,
) -> Result<Vec<Option<ItemStack>>, ()> {
    load_inventory(host, data, player)?.ok_or(())
}

/// Debit the selected slot from the same validated snapshot used for the
/// menu. Keep the original count width and all other saved fields intact.
pub(crate) fn withdraw_slot(
    host: &dyn Host,
    data: &mut Compound,
    player: u128,
    slot: usize,
    expected: &ItemStack,
    taken: u32,
) -> Result<(), ()> {
    let remaining = expected.count().checked_sub(taken).ok_or(())?;
    if taken == 0 || slot >= SLOTS {
        return Err(());
    }
    let Some(Tag::Compound(inventory)) = data.get_mut(&player_key(player).as_str().into()) else {
        return Err(());
    };
    let key = slot.to_string();
    let key = key.as_str().into();
    let Some(Tag::Compound(stack)) = inventory.get_mut(&key) else {
        return Err(());
    };
    if ItemStack::from_nbt(host, stack).as_ref() != Some(expected) {
        return Err(());
    }
    if remaining == 0 {
        inventory.remove(&key);
    } else {
        let count = match stack.get(&"count".into()) {
            Some(Tag::Byte(_)) => Tag::Byte(i8::try_from(remaining).map_err(|_| ())?),
            Some(Tag::Short(_)) => Tag::Short(i16::try_from(remaining).map_err(|_| ())?),
            Some(Tag::Int(_)) => Tag::Int(i32::try_from(remaining).map_err(|_| ())?),
            Some(Tag::Long(_)) => Tag::Long(i64::from(remaining)),
            _ => return Err(()),
        };
        stack.insert("count".into(), count);
    }
    Ok(())
}

fn encode(host: &dyn Host, slots: &[Option<ItemStack>]) -> Result<Compound, ()> {
    let mut inventory = Compound::new();
    for (slot, stack) in slots.iter().enumerate() {
        if let Some(stack) = stack {
            inventory.insert(
                slot.to_string().as_str().into(),
                Tag::Compound(stack.to_nbt(host).ok_or(())?),
            );
        }
    }
    Ok(inventory)
}

pub fn set_inventory(
    host: &dyn Host,
    data: &mut Compound,
    player: u128,
    slots: &[Option<ItemStack>],
) -> Result<(), ()> {
    data.insert(
        player_key(player).as_str().into(),
        Tag::Compound(encode(host, slots)?),
    );
    Ok(())
}

pub fn replace(
    host: &mut dyn ServerHost,
    entity: BlockEntityRef,
    data: Compound,
) -> Result<(), ()> {
    // A merge would retain the keys of items that the player took.
    entity
        .replace_data(host, data)
        .map_err(|_| ())?
        .then_some(())
        .ok_or(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claim_inspection_does_not_resolve_slots_or_treat_aliases_as_missing() {
        let mut data = Compound::from([
            (
                player_key(1).as_str().into(),
                Tag::Compound(Compound::new()),
            ),
            (player_key(2).as_str().into(), Tag::Int(77)),
            (
                "lootr_player_0000000000000000000000000000000A".into(),
                Tag::Compound(Compound::new()),
            ),
        ]);
        assert_eq!(claim_status(&data, 1), "That UUID has a saved Lootr claim.");
        assert!(claim_status(&data, 2).contains("unreadable"));
        assert!(claim_status(&data, 3).contains("does not have"));
        assert!(claim_status(&data, 10).contains("ambiguous"));
        data.insert(
            player_key(10).as_str().into(),
            Tag::Compound(Compound::new()),
        );
        assert!(claim_status(&data, 10).contains("ambiguous"));
    }

    #[test]
    fn claim_pages_are_bounded_exclusive_and_do_not_decode_or_modify_values() {
        let mut data = Compound::new();
        for id in (0..19).rev().chain([u128::MAX]) {
            data.insert(
                player_key(id).as_str().into(),
                Tag::Compound(Compound::from([(
                    "unsupported_slot".into(),
                    Tag::String("private payload".into()),
                )])),
            );
        }
        data.insert(player_key(20).as_str().into(), Tag::Int(1));
        data.insert("lootr_player_bad".into(), Tag::Compound(Compound::new()));
        data.insert(
            "lootr_player_0000000000000000000000000000000A".into(),
            Tag::Compound(Compound::new()),
        );
        let before = data.clone();
        for (after, expected, more) in [
            (None, (0..8).collect::<Vec<_>>(), true),
            (Some(7), (8..16).collect(), true),
            (Some(15), vec![16, 17, 18, u128::MAX], false),
            (Some(u128::MAX), vec![], false),
        ] {
            let page = claim_page(&data, after);
            assert_eq!(page.total, 20);
            assert_eq!(page.owners, expected);
            assert_eq!(page.has_more, more);
        }
        assert_eq!(data, before);
    }

    #[test]
    fn converting_a_literal_title_never_uses_a_lossy_name_projection() {
        let mut data = Compound::from([
            (
                "LootTable".into(),
                Tag::String("lootr_qa:chests/sample".into()),
            ),
            ("LootTableSeed".into(), Tag::Long(-367)),
            ("id".into(), Tag::String("minecraft:chest".into())),
            ("x".into(), Tag::Int(7)),
            ("y".into(), Tag::Int(64)),
            ("z".into(), Tag::Int(-10)),
            ("CustomName".into(), Tag::String("Enchanted 📦".into())),
        ]);
        let pos = [7, 64, -10];
        assert_eq!(
            portable_conversion_title(&data, "minecraft:chest", pos, true),
            Ok(Some("Enchanted 📦".into()))
        );
        assert_eq!(
            portable_conversion_title(&data, "minecraft:chest", pos, false),
            Err(())
        );
        let Tag::String(name) = data.get_mut(&"CustomName".into()).unwrap() else {
            unreachable!();
        };
        name.0 = vec![0xd800];
        assert_eq!(
            portable_conversion_title(&data, "minecraft:chest", pos, true),
            Err(())
        );
    }

    #[test]
    fn manual_conversion_refuses_unhandled_or_inconsistent_saved_metadata() {
        let pos = [7, 64, -10];
        let pending = Compound::from([(
            "LootTable".into(),
            Tag::String("lootr_qa:chests/sample".into()),
        )]);
        for (field, value) in [
            (
                "CustomName",
                Tag::Compound(Compound::from([
                    ("text".into(), Tag::String("Styled".into())),
                    ("color".into(), Tag::String("aqua".into())),
                ])),
            ),
            ("LootTableSeed", Tag::Int(-1)),
            ("Items", Tag::List(vec![Tag::Compound(Compound::new())])),
            ("Items", Tag::Byte(0)),
            ("lock", Tag::String("key".into())),
            (
                "components",
                Tag::Compound(Compound::from([("example:tag".into(), Tag::Int(1))])),
            ),
            ("keepPacked", Tag::Byte(1)),
            ("y", Tag::Int(65)),
            ("id", Tag::String("minecraft:barrel".into())),
            ("example:save_data", Tag::String("untouched".into())),
        ] {
            let mut data = pending.clone();
            data.insert(field.into(), value);
            assert_eq!(
                portable_conversion_title(&data, "minecraft:chest", pos, true),
                Err(()),
                "{field}"
            );
        }
        assert_eq!(
            portable_conversion_title(&pending, "minecraft:chest", pos, true),
            Ok(None)
        );
    }
    use crate::api::{prelude::ItemsHost, testing::FakeHost};

    #[test]
    fn detaching_pending_loot_keeps_unrelated_fields_and_backup_for_restore() {
        let mut original = Compound::new();
        original.insert(
            "LootTable".into(),
            Tag::String("fixture:chests/test".into()),
        );
        original.insert("LootTableSeed".into(), Tag::Long(i64::MIN));
        original.insert("CustomName".into(), Tag::String("Named fixture".into()));
        original.insert("Unrelated".into(), Tag::Int(23));

        let detached = without_pending_loot(&original);
        assert!(!detached.contains_key(&"LootTable".into()));
        assert!(!detached.contains_key(&"LootTableSeed".into()));
        for key in ["CustomName", "Unrelated"] {
            assert_eq!(detached.get(&key.into()), original.get(&key.into()));
        }
        let new = initial_data("fixture:chests/test", Some("Named fixture"), &original);
        assert_eq!(new.get(&TABLE_SEED.into()), Some(&Tag::Long(i64::MIN)));
        assert_eq!(
            original.get(&"LootTableSeed".into()),
            Some(&Tag::Long(i64::MIN))
        );
        assert_eq!(
            table(&original, "LootTable").as_deref(),
            Some("fixture:chests/test")
        );
    }

    #[test]
    fn conversion_only_copies_a_typed_seed_and_resets_keep_it() {
        let table = "fixture:chests/test";
        let mut original = Compound::new();
        original.insert("Items".into(), Tag::Int(99));
        assert!(!initial_data(table, None, &original).contains_key(&TABLE_SEED.into()));
        original.insert("LootTableSeed".into(), Tag::Int(123));
        assert!(!initial_data(table, None, &original).contains_key(&TABLE_SEED.into()));
        for seed in [0, i64::MIN, i64::MAX] {
            original.insert("LootTableSeed".into(), Tag::Long(seed));
            let mut data = initial_data(table, Some("Fixture"), &original);
            assert!(!data.contains_key(&"Items".into()));
            assert!(!data.contains_key(&"LootTableSeed".into()));
            set_inventory(&FakeHost::new(), &mut data, 1, &[]).unwrap();
            clear_inventories(&mut data);
            assert!(!has_inventory(&data, 1));
            assert_eq!(data.get(&TABLE_SEED.into()), Some(&Tag::Long(seed)));
            assert_eq!(super::table(&data, TABLE).as_deref(), Some(table));
        }
    }

    #[test]
    fn personal_slots_preserve_components_and_an_empty_inventory_remains_claimed() {
        let mut host = FakeHost::new();
        let item = Identifier::parse("minecraft:iron_sword").unwrap();
        host.registries.resolve_items([item.clone()]).unwrap();
        let mut sword = ItemStack::of(host.item_key(&item).unwrap());
        sword.set_damage(24);
        let mut slots = vec![None; SLOTS];
        slots[7] = Some(sword);
        let mut data = Compound::new();
        data.insert(
            player_key(1).as_str().into(),
            Tag::Compound(encode(&host, &slots).unwrap()),
        );
        data.insert(
            player_key(2).as_str().into(),
            Tag::Compound(Compound::new()),
        );

        let load = |player| {
            let Some(Tag::Compound(inventory)) = data.get(&player_key(player).as_str().into())
            else {
                panic!("missing personal inventory");
            };
            decode(&host, inventory).unwrap()
        };
        let first = load(1);
        assert_eq!(first[7].as_ref().unwrap().damage(), 24);
        assert_eq!(first.iter().flatten().count(), 1);
        assert!(load(2).iter().all(Option::is_none));
        assert!(has_inventory(&data, 2));
        assert!(!has_inventory(&data, 3));
    }

    #[test]
    fn resetting_one_claim_does_not_change_another() {
        let mut data = Compound::new();
        data.insert(
            player_key(1).as_str().into(),
            Tag::Compound(Compound::new()),
        );
        data.insert(
            player_key(2).as_str().into(),
            Tag::Compound(Compound::new()),
        );
        data.insert(
            "lootr_table".into(),
            Tag::String("minecraft:chests/simple_dungeon".into()),
        );
        assert_eq!(claimed_players(&data), 2);
        let host = FakeHost::new();
        assert_eq!(
            reset_owned_claim(&host, &mut data, 1),
            TargetedReset::Removed
        );
        assert_eq!(
            reset_owned_claim(&host, &mut data, 1),
            TargetedReset::Missing
        );
        assert!(!has_inventory(&data, 1));
        assert!(has_inventory(&data, 2));
        assert_eq!(claimed_players(&data), 1);
        clear_inventories(&mut data);
        assert_eq!(claimed_players(&data), 0);
        assert!(table(&data, TABLE).is_some());
    }

    #[test]
    fn targeted_reset_preserves_an_unreadable_claim_byte_for_byte() {
        let mut host = FakeHost::new();
        host.registries
            .resolve_items([Identifier::parse("minecraft:emerald").unwrap()])
            .unwrap();
        let valid = Tag::compound([
            ("id", Tag::String("minecraft:emerald".into())),
            ("count", Tag::Int(1)),
        ]);
        let cases = [
            Tag::Int(9),
            Tag::compound([("27", valid.clone())]),
            Tag::compound([("00", valid.clone())]),
            Tag::compound([(
                "0",
                Tag::compound([("id", Tag::String("minecraft:emerald".into()))]),
            )]),
            Tag::compound([(
                "0",
                Tag::compound([
                    ("id", Tag::String("fixture:missing_item".into())),
                    ("count", Tag::Int(1)),
                ]),
            )]),
            Tag::compound([(
                "0",
                Tag::compound([
                    ("id", Tag::String("minecraft:emerald".into())),
                    ("count", Tag::Int(1)),
                    ("fixture_future_field", Tag::Int(1)),
                ]),
            )]),
        ];
        for record in cases {
            let mut data = Compound::from([
                (player_key(1).as_str().into(), record),
                (
                    player_key(2).as_str().into(),
                    Tag::compound([("26", valid.clone())]),
                ),
                (TABLE_SEED.into(), Tag::Long(-771)),
                ("lootr_refresh_at".into(), Tag::Long(100_000)),
            ]);
            let before = data.clone();
            assert_eq!(
                reset_owned_claim(&host, &mut data, 1),
                TargetedReset::Unreadable
            );
            assert_eq!(data, before);
            // Refusal is per owner. A deliberate reset may still remove the
            // neighbor's known claim without modifying the affected record.
            assert_eq!(
                reset_owned_claim(&host, &mut data, 2),
                TargetedReset::Removed
            );
            let mut expected = before;
            expected.remove(&player_key(2).as_str().into());
            assert_eq!(data, expected);
        }
    }

    #[test]
    fn targeted_reset_never_chooses_between_aliased_owner_keys() {
        let host = FakeHost::new();
        let alias = format!("{PLAYER_PREFIX}{:032X}", 0xab_u128);
        let mut data = Compound::from([(alias.as_str().into(), Tag::Compound(Compound::new()))]);
        for _ in 0..2 {
            let before = data.clone();
            assert_eq!(
                reset_owned_claim(&host, &mut data, 0xab),
                TargetedReset::AmbiguousOwner
            );
            assert_eq!(data, before);
            set_inventory(&host, &mut data, 0xab, &[]).unwrap();
        }
    }

    #[test]
    fn only_a_truly_missing_claim_can_open_with_a_new_roll() {
        let host = FakeHost::new();
        let alias = format!("{PLAYER_PREFIX}{:032X}", 0xab_u128);
        let mut data = Compound::new();
        assert_eq!(load_inventory(&host, &data, 0xab), Ok(None));
        data.insert(alias.as_str().into(), Tag::Compound(Compound::new()));
        assert!(load_inventory(&host, &data, 0xab).is_err());
        set_inventory(&host, &mut data, 0xab, &[]).unwrap();
        assert!(read_inventory(&host, &data, 0xab).is_err());
        let other = 0xcd;
        data.insert(
            player_key(other).as_str().into(),
            Tag::compound([("27", Tag::String("unknown fixture slot".into()))]),
        );
        assert!(load_inventory(&host, &data, other).is_err());
        set_inventory(&host, &mut data, 1, &[]).unwrap();
        assert!(
            read_inventory(&host, &data, 1)
                .unwrap()
                .iter()
                .all(Option::is_none)
        );
    }

    #[test]
    fn debit_changes_only_the_selected_saved_slot_count() {
        let mut host = FakeHost::new();
        let id = Identifier::parse("minecraft:emerald").unwrap();
        host.registries.resolve_items([id]).unwrap();
        let owner = player_key(1);
        let untouched = Tag::compound([
            ("id", Tag::String("minecraft:emerald".into())),
            ("count", Tag::Short(2)),
            (
                "components",
                Tag::compound([("minecraft:custom_data", Tag::Int(71))]),
            ),
        ]);
        let mut data = Compound::from([(
            owner.as_str().into(),
            Tag::compound([
                (
                    "0",
                    Tag::compound([
                        ("id", Tag::String("minecraft:emerald".into())),
                        ("count", Tag::Byte(4)),
                    ]),
                ),
                ("12", untouched.clone()),
            ]),
        )]);
        let selected = read_inventory(&host, &data, 1).unwrap().remove(0).unwrap();
        let before = data.clone();
        assert!(withdraw_slot(&host, &mut data, 1, 0, &selected, 5).is_err());
        assert_eq!(data, before);
        withdraw_slot(&host, &mut data, 1, 0, &selected, 1).unwrap();
        let Tag::Compound(saved) = data.get(&owner.as_str().into()).unwrap() else {
            panic!("expected compound")
        };
        assert_eq!(saved.get(&"12".into()), Some(&untouched));
        assert_eq!(
            saved.get(&"0".into()),
            Some(&Tag::compound([
                ("id", Tag::String("minecraft:emerald".into())),
                ("count", Tag::Byte(3))
            ]))
        );
        let after = data.clone();
        assert!(withdraw_slot(&host, &mut data, 1, 0, &selected, 1).is_err());
        assert_eq!(data, after);
    }
}
