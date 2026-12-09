# Third-party loot table adapter fixture

This fixture exercises Horizon 26.3 (`11cd4438f756aa5ed1fb90802dfde0cf7a9e38be`)
with the separately built `lootr_storage_probe` and
[`loot-adapter-pack`](../tests/fixtures/loot-adapter-pack). Neither is bundled
with the gameplay mod. Only use them in disposable worlds.

The data pack's `lootr_adapter_qa:chests/contract` table has one plain iron
nugget before any hook. The probe's `loot_table_load` listener appends a
diamond control, an emerald gated by its custom condition and changed
from one to three by its custom function, and a gold nugget denied by that
condition. The table-load callback receives Horizon loot JSON after pack
translation. Use its singular `condition` and `modifier` fields, not the
Minecraft source pack fields `conditions` and `functions`. The items and
world loot engines both use this normalized form. No other table is changed. The level-two
`/lootr-adapter-report` command reports aggregate callback counts only.
It does not print any item, UUID, or saved slot. This is a fixture for
standard Horizon extensions, not an extension API added to Lootr.

## Disposable world checks

1. Build the standalone probe with
   `python tools/storage_probe.py --cli <pinned-cargo-horizon-mod> --wasm`
   and install it alongside the matching Lootr package on a loopback
   dedicated server and its two test clients. Put the fixture data pack
   in the test world's `datapacks` directory. Disable automatic
   on-load conversion and timers for this test.
2. Place a pending loot-table barrel with the fixture table and a known
   negative seed. A's first open should receive one iron nugget, one
   diamond and three emeralds, with no gold nugget. B's claim is still
   absent. Have A take the items, B open their separate claim, and A
   reopen. The custom function runs only for fresh claims. Neither
   private roll should fire the shared `container_loot_filled`
   callback. Read both menus or the separate owner tags, then verify
   the barrel has no exposed public storage via `lootr-storage-probe`.
3. Place an ordinary vanilla chest using the same pending table
   above an active hopper. That hopper must start the vanilla fill
   before any player opens it. Verify the probe observes the shared
   fill once, and count the combined stored items in the hopper and
   chest after the transfer. Keep a second, ordinarily stocked
   vanilla container with no table as an unchanged control.
4. Stop and restart the server with the same save. No private claim or
   ordinary filled chest should reroll. Verify both original claims,
   the signed seed and ordinary items. Reopen and try to withdraw
   again as the spent owner. No additional items or loose drops
   should be created. Separately repeat on a stopped v0.4.4 fixture in
   which the first owner took the original unmodified table's nugget.
   The old payout remains spent, while the second owner gets the
   adapted roll only on their own first open.

These checks distinguish the data-load and roll-time hooks from the
public-storage path. A native mod trusted with raw world NBT is not
sandboxed away from saved claims by this port. An adapter that needs
an authoritative opener entity, equipment, luck or explicit seed is
subject to the [pinned roll-context gaps](QA-ROLL-CONTEXT.md). A private
roll does not become a public fill merely to make an adapter run.
The fixture does not claim compatibility with Create, Jade, Sherds
or third-party holder replacement.
