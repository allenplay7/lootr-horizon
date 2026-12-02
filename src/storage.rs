use crate::api::{
    BlockEntityRef, Compound, EntityRef, Host, Identifier, ItemStack, PlayerRef, ServerHost, Tag,
};

pub const TABLE: &str = "lootr_table";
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
) -> Result<(), ()> {
    let mut data = Compound::new();
    data.insert(TABLE.into(), Tag::String(table.into()));
    if let Some(title) = title {
        data.insert(TITLE.into(), Tag::String(title.into()));
    }
    entity
        .merge_data(host, data)
        .map_err(|_| ())?
        .then_some(())
        .ok_or(())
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

pub fn claim_inventory(
    host: &mut dyn ServerHost,
    data: &mut Compound,
    player: PlayerRef,
    roll: impl FnOnce(&mut dyn ServerHost, EntityRef) -> Result<Vec<ItemStack>, ()>,
) -> Result<(Vec<Option<ItemStack>>, bool), ()> {
    let uuid = player.uuid();
    if has_inventory(data, uuid) {
        return Ok((read_inventory(host, data, uuid)?, false));
    }
    let stacks = roll(host, player.entity())?;
    let mut slots: Vec<_> = stacks.into_iter().take(SLOTS).map(Some).collect();
    slots.resize_with(SLOTS, || None);
    set_inventory(host, data, uuid, &slots)?;
    Ok((slots, true))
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
    use crate::api::{
        prelude::{EntitiesHost, ItemsHost, PlayersHost},
        testing::FakeHost,
    };

    #[test]
    fn only_new_claims_roll_with_their_own_opener_entity() {
        let mut host = FakeHost::new();
        let level = host.level("minecraft:overworld").unwrap();
        host.players.join(11, 101, level);
        host.players.join(22, 202, level);
        host.players.acting = Some(11);
        let item = Identifier::parse("minecraft:diamond").unwrap();
        host.registries.resolve_items([item.clone()]).unwrap();
        let item = host.item_key(&item).unwrap();
        let first = host.player(11).unwrap();
        let second = host.player(22).unwrap();
        let mut data = Compound::new();
        let (_, new) = claim_inventory(&mut host, &mut data, first, |_, opener| {
            assert_eq!(opener, first.entity());
            Ok(Vec::new())
        })
        .unwrap();
        assert!(new);
        assert!(claim_inventory(&mut host, &mut data, second, |_, _| Err(())).is_err());
        assert!(!has_inventory(&data, second.uuid()));
        let (slots, new) = claim_inventory(&mut host, &mut data, second, |_, opener| {
            assert_eq!(opener, second.entity());
            Ok(vec![ItemStack::of(item)])
        })
        .unwrap();
        assert!(new);
        assert_eq!(slots.iter().flatten().count(), 1);
        let (slots, new) = claim_inventory(&mut host, &mut data, first, |_, _| {
            panic!("an empty saved claim must not reroll")
        })
        .unwrap();
        assert!(!new);
        assert!(slots.iter().all(Option::is_none));
        assert_eq!(claimed_players(&data), 2);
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
