# Disposable multiplayer check for full inventories

Run this check on the pinned Horizon 26.3 host with each candidate package format. Start a **new** disposable LAN world with two survival players, A (host) and B (guest). B begins with an empty main inventory. Copy the [fixture data pack](../tests/fixtures/custom-loot-pack) into the world's `datapacks` folder before starting the world.

1. Place a pending vanilla chest with `{LootTable:"lootr_qa:chests/overflow",LootTableSeed:-1234567890123L}` and an ordinary barrel stocked with one diamond. Neither fixture should have a hopper or open exposure to mobs.
2. A opens the chest first. It converts and A sees a single stack of four emeralds. Close A's menu without taking anything. Keep A close enough to see any item drops.
3. Fill B's entire 36-slot main inventory with `/give <B> minecraft:cobblestone 2304`. Confirm the setup itself left no item entities nearby. B opens the converted chest and sees their own stack of four emeralds. Have B shift-click it. The four remain in B's menu and no item entity spawns. A's claim and the shared block inventory are unchanged.
4. Close B's menu and run `/item replace entity <B> hotbar.0 with minecraft:emerald 63`. B reopens and shift-clicks. Only one emerald fits, leaving three in the private slot and 64 in B's inventory. No world item spawns. Save and fully restart the host.
5. Rejoin with the same identities. B sees three private emeralds and has 64 in their main inventory. B right-clicks while full and nothing moves. Close the menu, empty B's second hotbar slot with `/item replace entity <B> hotbar.1 with minecraft:air`, and reopen. One right-click leaves two in the private slot. Shift-clicking those two empties the claim and brings B's total to 67 emeralds. Closing and reopening must not reroll the spent claim.
6. A still has four emeralds in their private menu and none in their player inventory. The ordinary barrel still has one diamond, the converted chest has no shared items, and there are no loose emeralds. If any item count, claim, or drop differs, the check fails.

On v0.4.3, the full-inventory shift-click in step 3 removes the stack from the claim and can spawn an owner-targeted item entity. The candidate leaves it private. No save format change is needed for claims that have not been withdrawn.

## Refuse an unrecognized slot without changing the save

Use a separate disposable two-player world with refresh and decay disabled.
Create one private claim per player in the four-emerald fixture, close both
menus, and confirm the ordinary barrel contains one diamond. Use survival
players with room for the four emeralds and no emeralds in their inventory.

1. Read A's UUID with the operator's `data get entity` command and use its
   32 lowercase hexadecimal digits in `lootr_player_<uuid>`. Use the command
   below to insert an unrecognized slot into A's claim. Record the entire
   synthetic claim with `data get block`. Slot 27 is outside 0–26.

   ```mcfunction
   data modify block <pos> lootr_player_<uuid>."27" set value {id:"minecraft:diamond",count:1}
   ```

2. A should get the private refusal message and no menu, items or new roll.
   B should still see exactly four emeralds in B's own menu and withdraw
   them once. Compare A's saved claim against the snapshot from step 1.
3. Save and fully restart. A should still be refused and the saved claim
   should be unchanged. B's claim is empty, B still has four emeralds, and
   the ordinary barrel still contains its one diamond. Check that no loose
   emeralds or diamonds were created.
4. Remove only the synthetic slot with the command below. A should now see
   the original four emeralds. Withdraw those four, then close, reopen, and
   restart. Both private menus should stay empty, with four emeralds
   withdrawn per player.

   ```mcfunction
   data remove block <pos> lootr_player_<uuid>."27"
   ```

A level-2 operator may explicitly reset a broken claim, and a configured
refresh can still replace old claims. Opening or withdrawing does not repair
or discard an unrecognized private slot.

### Refuse a malformed saved stack in an otherwise valid slot

Repeat the two-player check on separate disposable copies, using an existing
stocked slot in A's claim instead of adding slot 27. Confirm its original
saved item and explicit count before each variant.

- Remove just the slot's `count` via `data remove block`. A must not see an
  implied one-item stack. B can still withdraw B's own four emeralds once.
- On a different disposable copy, add a synthetic top-level `extension:1`
  inside that same slot via `data modify block`, beside `id` and `count`,
  not inside `components`. A must not get a menu that silently ignores it.

Compare the entire affected claim after the attempted open and again after
a full host restart. Restore the original count or remove only the synthetic
field, then verify that A can withdraw the original four emeralds once.
Both depleted claims, the ordinary barrel, exact item totals and absence
of loose items are the same controls as in the unrecognized-slot test.

### Refuse two spellings of the same saved owner

Repeat the four-emerald fixture with an A UUID containing at least one hex
letter. Stop both players' interactions, then copy A's canonical claim to
an alias by uppercasing one or more letters in the UUID suffix only. Keep
the `lootr_player_` prefix unchanged. Use the two exact key spellings in:

```mcfunction
data modify block <pos> <alias-key> set from block <pos> <canonical-key>
```

1. With both keys present, A must get a private refusal and no menu. Neither
   spelling may be changed. B must still be able to take exactly four emeralds
   from B's own claim. Check that the ordinary barrel still has its diamond.
2. In the disposable save, remove only A's canonical key. A's alias must
   still block a fresh roll. Check that no canonical claim or first-open
   credit was written, that the alias is unchanged, and that B's spent
   claim stays empty after a full host restart.
3. Copy the saved alias back to the canonical key and remove the alias.
   A can now take the original four emeralds exactly once. Restart again.
   Both claims must stay empty, with four emeralds per player and none on
   the ground. Compare the ordinary control and the saved claim keys.

This is a damaged-save control, not a change to the standard lower-case
save format or an automatic repair. Do not run it on a real save.

Use a separate fixture to exercise an already-open menu. Let A open a valid
claim, then have the operator insert the duplicate key before A clicks its
previously offered stack. The click must not debit either spelling or give A
an item. B must still be able to take their own stock. Save and restart with
both spellings present, confirm that A cannot open the claim, and then remove
only the synthetic alias before verifying one normal withdrawal for A.


## Preserve untouched saved slots during a withdrawal

Use a fresh disposable LAN save with the four-emerald fixture, two Survival
players and an ordinary barrel with one shared diamond. Disable refresh and
decay. Both players open the converted chest and close it without taking
anything. In the guest's claim only, use `data modify block` to set the
existing emerald count to the NBT byte `4b` and add a stack with count
`2s` and a literal name in a different slot. For example, if slot 12 is
unoccupied:

```mcfunction
data modify block <pos> lootr_player_<guest-uuid>."12" set value {id:"minecraft:diamond",count:2s,components:{"minecraft:custom_name":"Sealed sample"}}
```

Read back the whole block entity before continuing. Count types and the
component payload are part of the comparison. Use a separate world from
the malformed-save controls.

1. With a free main inventory slot, the guest right-clicks their emerald
   stack once. The only saved change is `4b` becoming `3b` in that slot.
   The guest receives one emerald. Their other slot, the host's private
   claim, the table and seed, and the ordinary barrel are unchanged.
2. Fully stop and restart the host. The guest must still see three
   emeralds and the named stack. Withdraw the last three. Only the
   emerald slot key is removed. The named stack must keep `2s` and the
   exact component payload in the saved claim.
3. Take the named stack. The guest has exactly four emeralds and two named
   diamonds. Their claim is an empty compound, not missing. Open it once
   more and again after a full restart. It stays empty. The host still
   sees four unwithdrawn private emeralds, and both players see the same
   one shared diamond in the ordinary barrel. There are no loose items.
