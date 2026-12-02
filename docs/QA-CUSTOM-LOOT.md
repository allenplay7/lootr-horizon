# Disposable-world check for a custom loot table and saved seed

Copy the [fixture data pack](../tests/fixtures/custom-loot-pack) to a disposable world's `datapacks` directory on the pinned Horizon build. Confirm the pack is enabled with `/datapack list enabled`.

1. Place a vanilla chest with `{LootTable:"lootr_qa:chests/sample",LootTableSeed:-1234567890123L}`. Before opening, confirm the vanilla seed with `/data get block <pos> LootTableSeed`.
2. Open it as one player, take the emerald, and close the menu. Confirm the block converted and `/data get block <pos> lootr_table_seed` still shows the original signed value.
3. Save and stop. Set `loot_table_blacklist = lootr_qa:chests/sample`. Restart and open the converted chest as a second player. Check for that player's own emerald, independent of the first player's empty claim.
4. Place and open an ordinary chest with the same custom table. It should stay vanilla and contain the data-pack emerald. On another restart, verify the first player's converted claim is still empty and the seed metadata is unchanged.

The fixed reward exercises routing and persistence. It does not prove deterministic rolls from the saved seed.
