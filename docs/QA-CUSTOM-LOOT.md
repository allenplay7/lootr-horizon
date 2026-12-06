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

### Check the handoff after a block write

Repeat the two-player literal-name fixture above through both first open
and operator preparation on separate pending blocks. Verify that the
uncontested placements retain the signed seeds, that preparation alone
does not roll loot, that the guest's withdrawn claim stays depleted after
restart, and that the ordinary diamond is still shared.

For the interrupted-placement control, use only a disposable instrumented
host. Inject the fixtures at the boundary between the successful block
write and Lootr's next read. A command run later in the same world does not
exercise this timing.

- After the initial write, change the target to a stocked ordinary barrel.
  The barrel and its contents are authoritative. Lootr must neither add its
  saved table or title nor restore the old chest over it.
- Keep the intended Lootr state but seed a different table and an existing
  claim into the new holder before the same read. Their exact values must
  survive. Lootr must not reuse them to open the pending conversion.
- Refuse initialization with the intended untouched holder present. On the
  recovery write, supply a stocked vanilla holder or another block before
  the restore read. Lootr must not replace that holder's data with the old
  pending table. As the clean control, let a refused initialization restore
  a fresh instance of the exact previous vanilla state and kind. Only this
  instance should receive the original saved data.

Save and restart after each control. Check exact NBT, both players' items,
and the separate ordinary chest. No private claim or loose item should be
created by a refused handoff. This is not atomic rollback. If a host update
supersedes a write, Lootr leaves the authoritative result alone, even when
that means it cannot restore the old detached pending data. The pinned
[host write](https://github.com/Cha0sCollective/Horizon/blob/0b14f8acfd97fa2c750e42795249dcc981178ca4/crates/horizon-client/src/game/native_hooks/shared.rs#L2022-L2037)
processes level events before returning. It does not return a committed
block-entity identity. A same-state, same-kind replacement with identical
empty metadata is therefore indistinguishable at this boundary. A
host-owned compare-and-replace transaction would also need to install the
new metadata before callbacks can observe or alter the placement.
