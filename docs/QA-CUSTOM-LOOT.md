# Disposable-world check for a custom loot table and saved seed

Copy the [fixture data pack](../tests/fixtures/custom-loot-pack) to a disposable world's `datapacks` directory on the pinned Horizon build. Confirm the pack is enabled with `/datapack list enabled`.

1. Place a vanilla chest with `{LootTable:"lootr_qa:chests/sample",LootTableSeed:-1234567890123L}`. Before opening, confirm the vanilla seed with `/data get block <pos> LootTableSeed`.
2. Open it as one player, take the emerald, and close the menu. Confirm the block converted and `/data get block <pos> lootr_table_seed` still shows the original signed value.
3. Save and stop. Set `loot_table_blacklist = lootr_qa:chests/sample`. Restart and open the converted chest as a second player. Check for that player's own emerald, independent of the first player's empty claim.
4. Place and open an ordinary chest with the same custom table. It should stay vanilla and contain the data-pack emerald. On another restart, verify the first player's converted claim is still empty and the seed metadata is unchanged.

The [handoff fixture](QA-CONVERSION-HANDOFF.md) separately checks interrupted placements.

The fixed reward exercises routing and persistence. It does not prove deterministic rolls from the saved seed.

## Regression check for conversion's old pending roll

Use the [structure-policy probe in PR #34](https://github.com/allenplay7/lootr-horizon/pull/34) in a disposable instance on the pinned host. Start a fresh seed-42 normal terrain world with its fixture data pack. With v0.4.3, a newly converted chest can emit one extra openerless vanilla fill while its old block entity is removed, even though the converted block has no shared slots. Later private opens are not vanilla fills.

With the fix, the generated chest's first hopper access still emits exactly one ordinary fill and transfers one emerald. Opening the separate pending chest at `9 150 9` converts it **without** any fill event at that position. Check the original signed seed, two independent claims, zero shared items, and a normal manually stocked chest. After a restart, the guest's emptied claim must stay empty and the host's untouched claim and ordinary inventories must remain unchanged. Also reopen a disposable save from the last prerelease to check that already-depleted and already-unopened claims work without a data migration.
## Verify containers with unportable metadata stay vanilla

Use a fresh disposable world with two Survival players. Set up two separate
unopened vanilla chests with the same one-emerald fixture table and distinct
signed seeds. Give one a literal `CustomName` string and the other a styled
compound such as `{text:"Styled",color:"aqua",extra:[{text:" cache",bold:1b}]}`.
Confirm the host saved the compound before opening. Keep an ordinary stocked
chest with one diamond for a second vanilla control.

The styled chest should stay vanilla and retain its exact title. The guest
can take its one shared emerald. The host must then see the same chest
empty, with no saved Lootr claims. The literal-named chest should convert
normally, keep its literal title and signed seed, and give each player an
independent one-emerald claim. Let only the guest take their own private item.

Save and restart. The rich title and depleted shared chest should remain
unchanged. The guest's spent private claim should still be empty and the
host's should still be stocked. The ordinary diamond stays shared, the
guest owns exactly two emeralds, and there should be no loose items.

### Refuse a title that cannot be copied losslessly

On a separate stopped disposable copy, replace the styled control's
`CustomName` with an NBT string containing a lone UTF-16 high surrogate.
Use an offline NBT editor that preserves raw Java modified-UTF units.
For the valid literal control, use a non-BMP character such as `🧭`.

The malformed string must not become a Lootr title containing a replacement
character. Check that the holder stays vanilla and gives at most the one
shared emerald. If the host already normalizes the string on load, record
that result separately. It is not a live reproduction of the invalid-title
case. The valid control should convert with the exact Unicode title,
same seed and one private emerald per owner. Repeat the shared/depleted
controls after a full LAN restart and count items as above.

### Check the recovered literal title

In Survival, break the literal-named Lootr chest after confirming it still
holds an unspent private claim. With the guest out of pickup range, collect
exactly one vanilla chest with the existing `minecraft:custom_name` only.
Do not expect any private items, pending table, or claim data on the drop.
Place the recovered chest and verify that its literal name remains while
both players see the same empty ordinary inventory. Repeat after restart.

The drop hook uses the removed block entity when the host provides its
snapshot. Explosion drops on this Horizon pin do not supply a block-entity
snapshot, so they do not gain a recovered title. Lootr never spawns a
replacement drop to compensate for missing data or another mod's drop rules.

### Check shulker lid clearance

In a disposable LAN world, put a solid block immediately east of an east-facing
pending vanilla shulker and another above an up-facing one. Click from an
unobstructed side. Neither box should open or convert, and both pending tables
and signed seeds should remain. Remove the blockers and verify that either box
converts with its original facing. A slab whose occupied half lies outside the
lid sweep must not obstruct an up-facing box.

After a private shulker has one claim, put the blocker back and let the other
player try to open it. No menu or guest claim should appear. Save and restart
with the blocker in place, then repeat the blocked attempt. Remove the blocker
and let the guest take their one item. The host's stock remains unchanged and
the guest's spent claim stays empty. An ordinary stocked box or chest must
remain shared, and no private item should spill.
