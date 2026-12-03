use serde_json::{Value, json};

#[test]
fn each_packaged_lootr_block_drops_one_empty_vanilla_container() {
    for (file, vanilla) in [
        (
            include_bytes!("../data/lootr/loot_table/blocks/lootr_chest.json").as_slice(),
            "minecraft:chest",
        ),
        (
            include_bytes!("../data/lootr/loot_table/blocks/lootr_trapped_chest.json").as_slice(),
            "minecraft:trapped_chest",
        ),
        (
            include_bytes!("../data/lootr/loot_table/blocks/lootr_barrel.json").as_slice(),
            "minecraft:barrel",
        ),
        (
            include_bytes!("../data/lootr/loot_table/blocks/lootr_shulker.json").as_slice(),
            "minecraft:shulker_box",
        ),
    ] {
        let table: Value = serde_json::from_slice(file).unwrap();
        // Match the pinned 26.3 condition codec and forbid extra rolls, item
        // counts, or modifiers that could copy private block-entity data.
        assert_eq!(
            table,
            json!({
                "type": "minecraft:block",
                "pools": [{
                    "rolls": 1,
                    "entries": [{"type": "minecraft:item", "name": vanilla}],
                    "condition": {"type": "minecraft:survives_explosion"}
                }]
            }),
            "{vanilla}",
        );
    }
}
