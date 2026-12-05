use crate::api::{ComponentId, Host, ItemResource, ItemStack, Tag};

// Horizon's Inventory slot numbers, excluding armour, offhand and other equipment.
const MAIN_SLOTS: usize = 36;

pub(super) struct Transfer {
    pub taken: u32,
    pub writes: Vec<(u32, ItemStack)>,
}

pub(super) fn stack_limit(host: &dyn Host, stack: &ItemStack) -> Option<u32> {
    let id = ComponentId::new("minecraft:max_stack_size")?;
    let Tag::Int(limit) = ItemResource::of(stack).value(host, &id)? else {
        return None;
    };
    u32::try_from(limit).ok().filter(|&limit| limit != 0)
}

/// Fit as much as possible into matching main inventory stacks, then empty slots.
/// The caller commits the corresponding claim decrement and inventory writes together.
/// Unlike the host's `/give` semantics, an unfit remainder never becomes a world entity.
pub(super) fn plan(
    source: &ItemStack,
    requested: u32,
    limit: u32,
    inventory: Vec<(u32, ItemStack)>,
) -> Transfer {
    let mut main = [const { None }; MAIN_SLOTS];
    for (slot, stack) in inventory {
        if let Some(cell) = main.get_mut(slot as usize) {
            *cell = Some(stack);
        }
    }
    let requested = requested.min(source.count());
    let mut left = requested;
    let mut writes = Vec::new();
    let resource = ItemResource::of(source);
    for (i, held) in main.iter().enumerate() {
        if left == 0 {
            break;
        }
        if let Some(held) = held
            && !source.is_damaged()
            && resource.matches(held)
        {
            let count = left.min(limit.saturating_sub(held.count()));
            if count > 0 {
                let stack = resource
                    .to_stack(held.count() + count)
                    .expect("a matching stack remains nonempty");
                writes.push((i as u32, stack));
                left -= count;
            }
        }
    }
    for (i, held) in main.iter().enumerate() {
        if left == 0 {
            break;
        }
        let count = left.min(limit);
        if held.is_none()
            && let Some(stack) = resource.to_stack(count)
        {
            writes.push((i as u32, stack));
            left -= count;
        }
    }
    Transfer {
        taken: requested - left,
        writes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{Identifier, prelude::ItemsHost, testing::FakeHost};

    fn items() -> (FakeHost, ItemStack, ItemStack) {
        let mut host = FakeHost::new();
        let pearl = Identifier::parse("minecraft:ender_pearl").unwrap();
        let stone = Identifier::parse("minecraft:stone").unwrap();
        host.registries.item_component(
            "minecraft:ender_pearl",
            "minecraft:max_stack_size",
            Tag::Int(16),
        );
        host.registries
            .resolve_items([pearl.clone(), stone.clone()])
            .unwrap();
        let pearl = ItemStack::new(host.item_key(&pearl).unwrap(), 4).unwrap();
        let stone = ItemStack::new(host.item_key(&stone).unwrap(), 64).unwrap();
        (host, pearl, stone)
    }

    fn fill(stack: &ItemStack) -> Vec<(u32, ItemStack)> {
        (0..MAIN_SLOTS as u32).map(|i| (i, stack.clone())).collect()
    }

    #[test]
    fn full_main_inventory_does_not_use_equipment_slots_or_overflow() {
        let (host, pearl, stone) = items();
        let mut inv = fill(&stone);
        inv.push((40, ItemStack::of(pearl.item())));
        let plan = plan(&pearl, 4, stack_limit(&host, &pearl).unwrap(), inv);
        assert_eq!(plan.taken, 0);
        assert!(plan.writes.is_empty());
    }

    #[test]
    fn takes_only_available_capacity_and_keeps_the_remainder() {
        let (host, pearl, stone) = items();
        let mut inv = fill(&stone);
        inv[9].1 = ItemStack::new(pearl.item(), 15).unwrap();
        let plan = plan(&pearl, u32::MAX, stack_limit(&host, &pearl).unwrap(), inv);
        assert_eq!(plan.taken, 1);
        assert_eq!(
            plan.writes,
            [(9, ItemStack::new(pearl.item(), 16).unwrap())]
        );
        assert_eq!(pearl.shrink(plan.taken).unwrap().count(), 3);
    }

    #[test]
    fn respects_component_overrides_and_never_combines_distinct_stacks() {
        let (host, mut pearl, stone) = items();
        pearl
            .set_components(
                [("minecraft:max_stack_size".into(), Tag::Int(8))]
                    .into_iter()
                    .collect(),
            )
            .unwrap();
        let mut same = pearl.clone();
        same.set_count(7).unwrap();
        let mut inv = fill(&stone);
        inv[1].1 = ItemStack::of(pearl.item());
        inv[2].1 = same;
        inv.retain(|(slot, _)| *slot != 0);
        let merge = plan(&pearl, 4, stack_limit(&host, &pearl).unwrap(), inv.clone());
        let resource = ItemResource::of(&pearl);
        assert_eq!(merge.taken, 4);
        assert_eq!(
            merge.writes,
            [
                (2, resource.to_stack(8).unwrap()),
                (0, resource.to_stack(3).unwrap())
            ]
        );
        let single = plan(&pearl, 1, stack_limit(&host, &pearl).unwrap(), inv);
        assert_eq!(single.taken, 1);
        assert_eq!(single.writes, [(2, resource.to_stack(8).unwrap())]);
    }
}
