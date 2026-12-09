use crate::api::{BlockEntityRef, Compound, Host, Identifier, ItemStack, ServerHost, Tag};

pub const TABLE: &str = "lootr_table";
const TABLE_SEED: &str = "lootr_table_seed";
pub const TITLE: &str = "lootr_title";
pub const SLOTS: usize = 27;
const PLAYER_PREFIX: &str = "lootr_player_";

pub fn table(data: &Compound, field: &str) -> Option<String> {
    let Tag::String(value) = data.get(&field.into())? else {
        return None;
    };
    let value = value.to_string_lossy();
    let id = Identifier::parse(&value).ok()?;
    Some(id.to_string())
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
    let key = player_key(player);
    if data.keys().any(|stored| {
        let stored = stored.to_string_lossy();
        stored != key
            && stored
                .strip_prefix(PLAYER_PREFIX)
                .is_some_and(|suffix| suffix.eq_ignore_ascii_case(&key[PLAYER_PREFIX.len()..]))
    }) {
        return TargetedReset::AmbiguousOwner;
    }
    let key = key.as_str().into();
    let inventory = match data.get(&key) {
        None => return TargetedReset::Missing,
        Some(Tag::Compound(inventory)) => inventory,
        Some(_) => return TargetedReset::Unreadable,
    };
    if !inventory.iter().all(|(key, value)| {
        let key = key.to_string_lossy();
        let Ok(slot) = key.parse::<usize>() else {
            return false;
        };
        if slot >= SLOTS || slot.to_string() != key {
            return false;
        }
        let Tag::Compound(stack) = value else {
            return false;
        };
        stack.keys().all(|field| {
            matches!(
                field.to_string_lossy().as_str(),
                "id" | "count" | "components"
            )
        }) && matches!(stack.get(&"id".into()), Some(Tag::String(id)) if id.to_string().is_ok())
            && stack.contains_key(&"count".into())
            && ItemStack::from_nbt(host, stack).is_some()
    }) {
        return TargetedReset::Unreadable;
    }
    data.remove(&key);
    TargetedReset::Removed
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

fn decode(host: &dyn Host, inventory: &Compound) -> Result<Vec<Option<ItemStack>>, ()> {
    (0..SLOTS)
        .map(
            |slot| match inventory.get(&slot.to_string().as_str().into()) {
                Some(Tag::Compound(stack)) => ItemStack::from_nbt(host, stack).map(Some).ok_or(()),
                None => Ok(None),
                _ => Err(()),
            },
        )
        .collect()
}

pub fn clear_inventories(data: &mut Compound) {
    data.retain(|name, _| {
        !name
            .to_string_lossy()
            .strip_prefix(PLAYER_PREFIX)
            .is_some_and(|id| id.len() == 32 && id.bytes().all(|byte| byte.is_ascii_hexdigit()))
    });
}

pub fn read_inventory(
    host: &dyn Host,
    data: &Compound,
    player: u128,
) -> Result<Vec<Option<ItemStack>>, ()> {
    let Some(Tag::Compound(inventory)) = data.get(&player_key(player).as_str().into()) else {
        return Err(());
    };
    decode(host, inventory)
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
}
