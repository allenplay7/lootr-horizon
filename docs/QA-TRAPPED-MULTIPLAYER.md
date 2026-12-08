# Disposable-world check for trapped-chest viewers

This is the live acceptance fixture for [#6](https://github.com/allenplay7/lootr-horizon/issues/6).
The Rust tests cover session accounting, not Horizon's network events or redstone updates.
Do not mark the issue done until the live fixture passes.

## Set up

1. Create a new throwaway world in a separate instance. Install the same checked Lootr package and
   pinned Horizon build on the host and guest. Use an integrated server opened to LAN, with a real
   guest connection and a different player UUID. Do not use fake players or an existing save.
2. Enable the [fixture data pack](../tests/fixtures/custom-loot-pack) in this new world and confirm it
   with `/datapack list enabled`. Leave conversion enabled, with refresh and decay disabled. Use
   two nearby players with empty inventories in survival. Disable pause on focus loss if both
   clients are on one machine.
3. Make a stone floor at a clear, loaded test site. The commands below assume coordinates
   `0 100 0` and supported dust at `1 100 0`. If needed, move both players onto the floor
   before starting. Keep both within reach and keep other redstone away from the dust.

   Run these as the host:

   ```mcfunction
   /fill -3 99 -3 6 99 3 minecraft:stone
   /setblock 0 100 0 minecraft:trapped_chest[facing=north]{LootTable:"lootr_qa:chests/sample",LootTableSeed:-1234567890123L}
   /setblock 1 100 0 minecraft:redstone_wire
   /setblock 4 100 0 minecraft:chest
   /item replace block 4 100 0 container.0 with minecraft:diamond
   ```

### Run the LAN checks with `horizon-ctl`

The driver uses the pinned build's local JSON control endpoints and two actual
Horizon clients. It only connects to the host's loopback LAN port. On one
Windows machine, launch the host and guest from separate test instances, with
distinct `--control-socket` paths ending in `.json`. Name the host world
`lootr-qa-trapped-<suffix>` and start it with cheats available. Build the test
site above, set `/defaultgamemode survival` so a newly joining guest is in
Survival, put the host at `2.5 100 -1.5` in Survival, and open LAN with no
guests connected. On the pinned host, `horizon-ctl lan status` can include the
local host in `guests`. The driver excludes that one local row, not any remote
players. Leave the second client on the title screen. Use separate
player profiles so the guest can join as the offline fixture identity
`LootrTrapGuest`. Do not use a signed-in guest profile that overrides this
name, an existing world, or the host's control endpoint for both roles.

```powershell
python tools/check_trapped_multiplayer.py --ctl C:\Horizon\horizon-ctl.exe --host-socket C:\Fixtures\trap-host.json --guest-socket C:\Fixtures\trap-guest.json --world lootr-qa-trapped-01 --report C:\Fixtures\trap-lan-result.json
```

The driver checks the setup before connecting its guest, then records the
five wire values, private withdrawal and reconnect checks, the ordinary
shared chest, and the saved signed seed from fresh command feedback. It calls
the pinned client's `disconnect` with the guest menu
still open. That path closes the remote transport without first issuing a
menu-close input. It does not terminate an existing process. The driver
leaves the clients open after the shared-chest check. At the end of the
initial phase it writes and reads back one random fixture marker in the
world's `lootr_qa:trap_restart` command storage. This does not modify a
container or an inventory. Save that disposable world before restarting.
For a fresh evidence
file after saving, stopping and reopening the host, disconnect the guest
to its title screen, reopen LAN with no guests, then rerun the same command
with `--after-restart C:\Fixtures\trap-lan-result.json` and a new `--report`
path. Use an initial report from this version of the driver. The second
phase reads the original marker before connecting the guest or starting
the destructive checks. A separate save with the same world name and
test setup cannot pass if it lacks that marker. Old reports without a
marker must be regenerated in a fresh disposable world.
The second phase rechecks saved claims, shared
storage and the seed before mining the trapped chest in Survival. It then
uses a new trap at the test position to exercise destruction while **both**
claims still contain an emerald. Each break must produce exactly one vanilla
trapped chest, no leftover nearby drops, and no change to either player's
other item counts. Finally the host places one recovered chest from the
hotbar. Placement must consume one item, the block must stay vanilla, and
both players must see empty slots and receive nothing from clicking them.
Clear unrelated dropped items and remove any pre-existing trapped chests
from both inventories before this phase. Leave a hotbar slot free on the
host for the first pickup. The driver parks the connected guest at
`6.5 100 3.5` during each break so a normal vanilla pickup by the guest
cannot interfere with the host's drop count. Keep the fixture floor there.
The fixture deliberately replaces the test trap,
so keep a stopped copy if you need to repeat it.

The driver does not start or stop either client. On Windows it uses
PowerShell's local TCP listener and process information to record the
Horizon host's PID and creation time. The second phase refuses to start
unless that host was launched after the initial report. Leaving and
reopening the world in the same process, changing the control endpoint
without restarting the game, or using an unrelated already-running host
does not count. Only the host process is checked, not a guest restart.
On other platforms record the actual restart separately. Package installation
and checksum evidence still need to be recorded separately. Windows CI
uses a disposable loopback listener to check process ownership. The
gameplay CI tests use modeled replies, not running game clients.

## Measure power and isolation

Read the dust at `1 100 0` with Horizon's block inspector (`horizon-ctl block 1 100 0`) or
the debug crosshair. The server can also check a specific value with
`execute if block 1 100 0 minecraft:redstone_wire[power=2]` from its console. Use an observer
that can read the block without closing a player's menu. **Do not** switch a viewer to chat or
change neighboring blocks to force a read or update. Allow ticks for the menu and redstone to settle.

| Step | Expected dust power | Other assertions |
| --- | --- | --- |
| Before either player opens the trapped chest | 0 | It is still a vanilla trapped chest with a pending table. |
| Host opens and leaves the menu open | 1 | It converts to `lootr:lootr_trapped_chest`. The host sees one emerald, takes it, and has exactly one in their inventory. The menu is now empty. |
| Guest opens while the host is still viewing | 2 | The guest sees their own emerald. The host's menu stays empty. |
| Host closes with Escape | 1 | The guest's menu remains open with its emerald. |
| Guest disconnects without sending a menu-close input first | 0 | Terminate only the guest game process with the menu still open. The host, block and wire stay loaded. Do not close the menu or use Save and Quit on the guest. |

Reconnect the guest under the same UUID. Let the guest take the remaining emerald and click
the now-empty slot again. Check that the guest has exactly one emerald and cannot collect
another. Reopen the host's claim and verify it is still empty. Close both menus and check
power 0. Then open the ordinary chest from both clients. The host takes its diamond and the guest sees the shared slot empty. Verify the block
is still `minecraft:chest`.

## Restart and check for duplication

Save and stop the host with both Lootr menus closed. Restart the host game, reopen the same
disposable world, and rejoin with the same two UUIDs. Verify:

- The wire stays at 0 until a menu opens. Both personal claims open empty, and each player still
  owns exactly one emerald. Clicking the empty menus produces no additional items.
- The trapped chest still has its original seed metadata (`/data get block 0 100 0 lootr_table_seed`).
  The ordinary chest is still vanilla and its shared slot is empty.
- After closing the menus, break the converted trapped chest in survival. Pick up the drops
  in a clear area. There should be one empty trapped chest and no emerald drops. Place the
  dropped chest and open it to check that it is vanilla and empty.
- Repeat the break check with a fresh fixture trapped chest. Have both players open and close
  it without taking anything, so it has two saved emeralds. Breaking it must drop neither of
  those emeralds. Each player should still own exactly the one emerald taken earlier.

The published v0.4.3 tables used the pre-26.3 loot-condition shape. On the pinned
host the converted block could be mined in Survival but yielded no chest, while
an ordinary vanilla chest still dropped normally. The fixed tables use the same
`condition.type` form as 26.3 vanilla. In a disposable world, also open and close
an eligible chest, barrel, and shulker box without taking loot, then mine each
one in Survival. Each must drop exactly one corresponding vanilla container and
no private loot. Do not add a fallback drop to the fixture itself.

Record the package SHA-256, Horizon revision, both player identities, the five measured power
values, and the restart observations. If any step fails, preserve the disposable world and both
clients' logs before trying a fix.

## Replace a viewed trap within one server tick

Use a new disposable copy of the main LAN fixture with the updated fixture
pack. Run `/scoreboard objectives add lootr_swap dummy` once. Open the chest
with both Survival players and leave their two emeralds in their separate
menus. Verify the supported wire is at power 2 before proceeding. From the
host console (not a viewer's chat screen), run
`function lootr_qa:trap_replace_same_tick`. Its commands remove and replace
only the trap at `0 100 0`, then record the wire power inside the function,
before the level tick can close stale menus. Use `scoreboard players get
#before lootr_swap` and `scoreboard players get #after lootr_swap`. Both must
report 1. A missing or zero `#before` means the test did not run the swap.

Allow ticks for both old menus to close. Neither player should gain any
emeralds or see any drops. The new trap stays at zero power. Add a fresh
pending table with `data merge block 0 100 0 {lootr_table:"lootr_qa:chests/sample",lootr_table_seed:-321L}`.
Before either player reopens it, verify the new holder has zero claims using
`lootr status 0 100 0`. Give the host one new claim and the guest the other.
Power should rise to 1 and then 2. Withdraw only the guest's emerald, save and
restart. The guest has one emerald and an empty private menu, the host's
emerald is still in the host's menu, and the ordinary chest still holds its
one diamond. No items from the removed holder should survive in either menu,
either inventory, or on the ground.

For the menu-handoff control, repeat the same-tick replacement with the
[disposable menu probe](QA-PRIVATE-ADVANCEMENTS.md#verify-another-mods-committed-menu-supersedes-the-queued-chest).
Have the instrumented host install a different window for the guest before
Lootr's next level tick. Send a click carrying the old Lootr window ID while
it is still stale. Lootr must not debit either claim or close the guest's new
window. The host's matching old window closes once. Keep a viewer at a
neighboring Lootr trap as a second control. That viewer stays open and keeps
their signal and loot. These controls require the instrumented timing, not
two commands typed on different ticks.

## Keep newer windows when one forced close triggers another menu

Use a new disposable two-client fixture and the
[storage probe](QA-AUTOMATION-PROBE.md), with `--game-tests` on the host.
Have both players open the same Lootr trap without taking anything and
verify the wire reads 2. Arm `lootr-menu-close-race-probe <first> <second>`
as an operator, then run `lootr reset-all 0 100 0` from the host console.
The first forced close lets the probe open an unrelated empty window for
the other player. The receiver gets a private `PASS` message and keeps
that window. The first player returns to the world. Which client receives
the control is immaterial.

The wire must reach 0, both old claims must be gone and neither player
must gain an item from the reset or the empty window. Close the control and
explicitly reopen the trap for each player. After one player withdraws their
emerald, the other player's saved emerald must stay stocked. Exercise closing
one viewer and disconnecting the other, then let the reconnected viewer take
their own emerald. Reopen both spent claims after a full host stop/start and
check for no further items, the original seed, and no loose drops. Separately
withdraw the ordinary chest's shared diamond once and verify it stays vanilla
and empty for both players. Never install the probe in a regular world.

## Verify one half of a paired chest with the conversion fix

Use this draft with the [pending-table fix in PR #35](https://github.com/allenplay7/lootr-horizon/pull/35). Take a new disposable normal-terrain seed-42 world with the [rearming observer and pack from PR #34](https://github.com/allenplay7/lootr-horizon/pull/34). Keep separate host logs for a fresh launch and a restart. The ordinary generated chest at `9 27 9` is the observer's positive control. Let a hopper beneath it fill, and verify exactly one ordinary roll and one emerald. Do not alter this generated chest otherwise.

1. Build a platform at Y=149 and join two north-facing vanilla trapped chests at `9 150 9` and `10 150 9`. Confirm their states are `left` and `right`. Give the left chest the fixture's buried-treasure table and seed `-1234567890123L`. Give the right chest a **different** data-pack table that yields one diamond, seed `-4000000000L`, and blacklist that table in this isolated instance. Put supported wire at `8 150 9`.
2. With two Survival players on opposite sides of the left chest, measure the wire as in the first fixture. The left half should convert to a single Lootr trap when first opened. The right half must stay vanilla, become single and keep its own unopened table and signed seed. The observer must report no old vanilla fill at `9 150 9`.
3. Let the guest take their own emerald while both players are viewing. Close the host's menu and disconnect the guest without a menu-close input. The wire should read `0 → 1 → 2 → 1 → 0`. The host's emerald remains in their own saved claim. Reconnect the guest and open the ordinary right half. It should give exactly one shared diamond, then stay vanilla and empty.
4. Save and restart. Check both identities, zero initial power, the signed seed, the stocked host claim and the depleted guest claim. Confirm the observer rearmed on the saved chunk and the ordinary chest did not reroll. In Survival break the left half with the guest out of pickup range. Collect exactly one vanilla trapped chest and no private items. Place that recovered item in a separate position and verify both players see an empty ordinary chest. No other inventory counts should change.

## Verify that out-of-range viewers stop powering the chest

In a disposable LAN world open the same converted trapped chest on two
clients and verify the adjacent wire reads 2. Place the host and guest on
opposite sides so neither blocks the other's click. Without sending a menu
click or close from the guest, teleport that player at least 12 blocks away
on a platform, leaving the host and chest loaded.

The guest's menu must close and power must fall to 1 while the host's menu
stays open. Both private inventories should still have their exact prior
contents. Return the guest and reopen to get power 2 again. Let only that
guest take their item, repeat the teleport, then close the host's menu.
Check that power falls to 1 and then 0, with no items created or dropped.

Repeat the teleport on a stocked ordinary trapped chest as a positive
control. It must still close, stop powering its own wire, and retain its
normal shared inventory. Save and restart the host. Verify signal 0 before
opening, an empty private claim for the guest, the other owner's original
stock, and the exact ordinary stock.
