# Disposable-world check for a custom loot table and saved seed

Copy the [fixture data pack](../tests/fixtures/custom-loot-pack) to a disposable world's `datapacks` directory on the pinned Horizon build. Confirm the pack is enabled with `/datapack list enabled`.

1. Place a vanilla chest with `{LootTable:"lootr_qa:chests/sample",LootTableSeed:-1234567890123L}`. Before opening, confirm the vanilla seed with `/data get block <pos> LootTableSeed`.
2. Open it as one player, take the emerald, and close the menu. Confirm the block converted and `/data get block <pos> lootr_table_seed` still shows the original signed value.
3. Save and stop. Set `loot_table_blacklist = lootr_qa:chests/sample`. Restart and open the converted chest as a second player. Check for that player's own emerald, independent of the first player's empty claim.
4. Place and open an ordinary chest with the same custom table. It should stay vanilla and contain the data-pack emerald. On another restart, verify the first player's converted claim is still empty and the seed metadata is unchanged.

The fixed reward exercises routing and persistence. It does not prove deterministic rolls from the saved seed.

## Regression check for conversion's old pending roll

Use the [structure-policy probe in PR #34](https://github.com/allenplay7/lootr-horizon/pull/34) in a disposable instance on the pinned host. Start a fresh seed-42 normal terrain world with its fixture data pack. With v0.4.3, a newly converted chest can emit one extra openerless vanilla fill while its old block entity is removed, even though the converted block has no shared slots. Later private opens are not vanilla fills.

With the fix, the generated chest's first hopper access still emits exactly one ordinary fill and transfers one emerald. Opening the separate pending chest at `9 150 9` converts it **without** any fill event at that position. Check the original signed seed, two independent claims, zero shared items, and a normal manually stocked chest. After a restart, the guest's emptied claim must stay empty and the host's untouched claim and ordinary inventories must remain unchanged. Also reopen a disposable save from the last prerelease to check that already-depleted and already-unopened claims work without a data migration.
### Check shulker lid clearance

Use two players with distinct UUIDs in a new disposable Horizon 26.3 world.
Place a solid block immediately east of an east-facing pending vanilla shulker
and above an up-facing one. Click from the side. Neither should open or convert,
and both tables and signed seeds should remain. Remove the blockers and verify
that the boxes convert with their original facings. A top slab whose occupied
half is outside the upward sweep must not obstruct an up-facing box.

With automatic chunk conversion enabled, place two further pending up-facing
shulkers in a loaded chunk, one blocked and one clear. Do not open them. Save
and restart with the chunk force-loaded. The clear box should convert without
any claim, while the blocked box keeps its original vanilla table and seed.

Put the blocker back after one player claims the private box. The second player
should receive neither a menu nor a claim, including after a full process
restart. Remove the obstacle and let only the second player take their item.
After a second restart their claim must still be empty, the first player's
original stock must remain, and an ordinary stocked vanilla container must
remain shared. No private items should exist as drops.

### Check vanilla metadata before conversion

Place a pending vanilla chest in a disposable LAN world using the custom table,
a signed seed, and a `CustomName` compound with text, an aqua color and a bold
sibling. Confirm the raw title with `data get block`. Have two players open it
and check that it stays vanilla. The first withdrawal should deplete the same
shared stack for both players. Save and restart. Check that the title still
contains the same fields and that neither player can obtain a refill.

Use another pending chest with a plain `CustomName` string. With the same world
settings it should convert when opened and retain its literal title and seed.
Let one player take an emerald and leave the second claim stocked. After
restart, only the spent claim should be empty. Check that a separate ordinary
container with an inserted diamond stays ordinary, with no loose private items.
