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

pub fn remove_inventory(data: &mut Compound, player: u128) -> bool {
    data.remove(&player_key(player).as_str().into()).is_some()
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

pub struct ClaimPage {
    pub total: usize,
    pub owners: Vec<u128>,
    pub has_more: bool,
}

/// Enumerate saved claim keys without decoding a single inventory. Keep only
/// the smallest page and one lookahead UUID, even for large or unordered saves.
pub fn claim_page(data: &Compound, after: Option<u128>) -> ClaimPage {
    let mut total = 0;
    let mut owners = BTreeSet::new();
    for (name, value) in data {
        if !matches!(value, Tag::Compound(_)) {
            continue;
        }
        let name = name.to_string_lossy();
        let Some(id) = name.strip_prefix(PLAYER_PREFIX) else {
            continue;
        };
        if id.len() != 32
            || !id
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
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
    fn claim_pages_are_bounded_sorted_read_only_and_skip_malformed_keys() {
        let mut data = Compound::new();
        for owner in (0..19).rev().chain([u128::MAX]) {
            let mut slots = Compound::new();
            if owner % 2 != 0 {
                // Listing must not attempt to resolve or expose this payload.
                slots.insert("0".into(), Tag::String("opaque fixture".into()));
            }
            data.insert(player_key(owner).as_str().into(), Tag::Compound(slots));
        }
        data.insert(player_key(20).as_str().into(), Tag::Int(1));
        data.insert("lootr_player_bad".into(), Tag::Compound(Compound::new()));
        data.insert(
            "lootr_player_0000000000000000000000000000000A".into(),
            Tag::Compound(Compound::new()),
        );
        data.insert(
            "lootr_opened_00000000000000000000000000000015".into(),
            Tag::Byte(1),
        );
        let saved = data.clone();

        let first = claim_page(&data, None);
        assert_eq!(first.total, 20);
        assert_eq!(first.owners, (0..8).collect::<Vec<_>>());
        assert!(first.has_more);
        let next = claim_page(&data, first.owners.last().copied());
        assert_eq!(next.total, 20);
        assert_eq!(next.owners, (8..16).collect::<Vec<_>>());
        assert!(next.has_more);
        let last = claim_page(&data, next.owners.last().copied());
        assert_eq!(last.owners, [16, 17, 18, u128::MAX]);
        assert!(!last.has_more);
        assert!(claim_page(&data, Some(u128::MAX)).owners.is_empty());
        assert_eq!(data, saved);
    }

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
        assert!(remove_inventory(&mut data, 1));
        assert!(!remove_inventory(&mut data, 1));
        assert!(!has_inventory(&data, 1));
        assert!(has_inventory(&data, 2));
        assert_eq!(claimed_players(&data), 1);
        clear_inventories(&mut data);
        assert_eq!(claimed_players(&data), 0);
        assert!(table(&data, TABLE).is_some());
    }
}
