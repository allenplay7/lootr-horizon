# Private claim read and withdrawal safety

Use a fresh disposable Horizon 26.3 fixture with the pinned build in
[`horizon-mod.toml`](../horizon-mod.toml) and the
[fixture data pack](../tests/fixtures/custom-loot-pack). Use two separate
clients with distinct test identities. Keep the following synthetic records,
inventory changes and restart tests out of real saves.

## Unreadable and ambiguous claim records

1. Place a pending vanilla chest with
   `{LootTable:"lootr_qa:chests/overflow",LootTableSeed:-987654321L}` and
   an ordinary barrel containing one diamond. Both players open the chest
   without taking anything. Each private claim should have four emeralds.
2. In the disposable save, copy A's claim under the same owner suffix with
   uppercase hexadecimal characters. A clicking their previously open
   menu must not withdraw or rewrite either record. B must still be able
   to take their four emeralds.
3. Close, save and stop the entire host process. Restart and verify A
   still cannot open that claim. Remove just the canonical spelling and
   confirm the alias alone does not permit a reroll. Move the alias back
   to the canonical key. A can now withdraw exactly the original four
   emeralds. Both spent claims must stay spent through another restart.
4. Repeat with an out-of-range slot or an item with a missing count in
   only A's canonical record. Verify a fresh open refuses, or a formerly
   open menu closes on the next withdrawal attempt. The affected record
   must not be rewritten and B's claim must remain usable.

## Full and partial inventory withdrawals

1. In a separate disposable world using the same loot table, preserve
   A's stocked claim. Give B's saved slot 0 a byte count of four and add
   a separate slot with two named diamonds using a short count. B must
   have a completely full main inventory.
2. Shift-click the emerald slot. The claim, player inventory and nearby
   dropped items must remain unchanged. Replace one occupied hotbar slot
   with 63 matching emeralds and try again. The hotbar stack becomes 64,
   the selected byte count becomes three, and the untouched diamond slot
   must keep its exact original data.
3. Repeat after a full server restart. A right click with the main
   inventory still full must do nothing. After freeing one slot, a right
   click takes one emerald and a shift click takes only the remainder.
   Take the named diamonds independently and check their component.
4. Save and restart. Both withdrawals keep their totals, repeated
   attempts from spent slots yield nothing, and no private items were
   dropped. A's claim and the ordinary barrel's diamond are unchanged.

These guards cover menu reads and withdrawals. The
[targeted reset fixture](QA-TARGETED-RESET.md) covers explicit one-owner
resets. Bulk reset and timed expiry are separate paths.
