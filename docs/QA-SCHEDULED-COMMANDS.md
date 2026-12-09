# Disposable-world check for scheduled Lootr commands

Use the package under test on the pinned Horizon build in a **new disposable world**, not a normal save. For deterministic deadline checks, freeze world time and advance it with `/tick sprint <ticks>`.

1. Start with `refresh_ticks = 60` and `decay_ticks = 180`. Place and open a waterlogged chest with a pending `minecraft:chests/simple_dungeon` loot table. Note its two deadlines with `/lootr status <pos>`. Advance a few ticks with the menu open.
2. Run `/lootr schedule-refresh <pos>`. Check that the refresh deadline is current game time plus 60, the decay deadline didn't change, and the claim and open menu survived. Run `/lootr schedule-decay <pos>` and check that it replaces only the decay deadline with current time plus 180.
3. Advance to the original refresh deadline. The menu and its loot should still be present. At the new deadline all saved claims should clear and the menu should close. The block and its decay deadline should survive the refresh.
4. Save and restart before decay. Check that the decay deadline is unchanged. Advance to it without reopening the chest. The position should become water and no private contents should drop.
5. On a filled ordinary chest, both commands should reject the target and leave its stored items alone. Restart with both durations set to zero. On a newly converted chest the schedule commands should report that they are disabled, with no stored deadline or change to its claim. The existing `/lootr decay <pos>` should still remove that chest immediately.

In integrated single-player, use the control socket to submit commands while the menu is open. On a dedicated test server, a second operator or the console can issue those commands instead.

## Select which containers start timers

The selectors apply to **new automatic deadlines** on private open.
Both `refresh_all` and `decay_all` default to `true` to preserve behavior
on existing Horizon configurations. With `false`, a matching dimension,
exact table ID, or table namespace is enough. Empty lists match nothing.
The tick duration must still be positive. Pending deadlines are not removed
or rewritten by changing the selectors. Explicit operator schedule commands
continue to work on any converted holder with the relevant duration enabled.

Use the `lootr_qa` data pack and two Survival players in a new disposable
pinned Horizon instance. Copy this configuration into that instance only:

```ini
refresh_ticks = 60
refresh_all = false
refresh_loot_tables = lootr_qa:chests/sample
decay_ticks = 120
decay_all = false
decay_dimensions = minecraft:the_nether
```

1. In the Overworld, place a pending chest with `lootr_qa:chests/sample`
   and one with `lootr_qa:chests/overflow`. Put the overflow table in a
   Nether chest too. Use different signed seeds and keep one ordinary
   vanilla barrel stocked with a diamond as the shared-storage control.
   Before opening, all three pending chests must have no Lootr timers.
2. Freeze world time at the fixture points. Open each as both players and
   record `/lootr status <pos>` and the signed seed. Only the Overworld sample
   starts a refresh. Only the Nether overflow chest starts a decay. The
   Overworld overflow chest still converts, but has no automatic deadline.
   Both players should see independent loot, never each other's withdrawals.
3. Stop the host before any deadline. Narrow the refresh selector by clearing
   `refresh_loot_tables` and restart with the same fixture, profiles and
   remaining settings. Check that the existing refresh and decay deadlines
   match the previous values. Advance time past both deadlines. The original
   selected claims refresh once and remain separate. Opening that chest
   again does not start a second automatic timer under the narrowed policy.
   The Nether chest disappears and drops no private items. The unselected
   Overworld overflow chest and ordinary barrel stay unchanged.
4. Schedule a refresh explicitly on the unselected Overworld overflow chest.
   It should get one deadline without changing either claim or ordinary
   storage. After expiry, stop and restart before reopening those claims.
   Check one new claim per owner, no repeated refill within one claim, no
   unexpected loose items, and the same one shared diamond.

For a separate namespace control, start a fresh disposable copy with
`refresh_loot_tables` empty and `refresh_modids = lootr_qa`. Both Overworld
tables now start refresh despite having different IDs. Setting `refresh_all`
back to `true` restores the existing global behavior. None of these cases
uses a structure tag or infers structure membership from a nearby start.

## Leave empty vanilla storage after timed decay

Use a new disposable LAN fixture on the pinned host with
`decay_ticks = 120`, `replace_when_decayed = true`, and refresh disabled.
Use the one-emerald table from the fixture data pack. Keep both players
in Survival with empty inventories and record the initial item-entity count.

1. Convert four isolated pending holders: a facing, waterlogged single
   chest, a trapped chest wired to supported dust, an upward-facing barrel
   and a downward-facing shulker. Record each original state and signed seed.
   Put a normal vanilla chest with a diamond nearby, away from the trapped
   chest's redstone. Do not leave the shulker's opening face obstructed.
2. With the clock frozen at tick T, open each as both players. Leave one
   stocked owner and one depleted owner on each holder. Advance to T+60
   and explicitly reschedule only the other three holders for T+180.
   Keep the last trapped-chest menu open while the clock advances to
   T+121, past its original deadline. Its owner should lose the private
   menu, the wire should return to zero, and neither player's item count
   should increase. The dust should respond normally to a later vanilla
   trapped-chest open and close.
3. Save and restart **before** T+180, then let those three deadlines
   expire on the restarted host. All four replacement blocks must be vanilla
   with their original facing. The chest is still single and waterlogged.
   Read their saved block-entity data and require no live LootTable,
   LootTableSeed, Lootr owner keys or Lootr deadlines. Open them as both
   players and check zero starting items. Put one ordinary diamond in one
   of the replacement barrels and confirm both players see that same item.
4. Save and restart again. Verify the replacements stay vanilla and only
   the deliberately stocked barrel contains an item. The ordinary control
   still shares its one diamond. No emeralds, container items or unexpected
   loose items should have spawned at any replacement.
5. In a separate disposable control use the default `replace_when_decayed =
   false`. A waterlogged private chest should still leave only water at
   expiry. With replacement enabled, the immediate operator `/lootr decay`
   command should still remove a clean target instead of replacing it.

### Refuse mixed private and vanilla data before decay

The pinned host [attempts to unpack pending vanilla loot during block-entity
removal](https://github.com/Cha0sCollective/Horizon/blob/0b14f8acfd97fa2c750e42795249dcc981178ca4/crates/horizon-client/src/game/blocks/spill.rs#L844-L862).
Lootr refuses a holder with vanilla loot metadata or unexpected shared items
in the block-entity snapshot before calling either world-write operation.
It does not strip those fields or consume the existing deadline.

1. In separate disposable copies use a clean, previously converted,
   waterlogged single chest with a stocked claim for one player and a
   depleted claim for the other. Include an ordinary chest with one diamond.
   With both menus closed, use the operator's `/data modify block` to seed a
   synthetic `LootTable` on the Lootr holder. Read it back and record the
   exact block state, claim NBT, signed seed, deadline, and item counts.
   Repeat on another copy with a nonempty `Items` list. Only count a variant
   if the synthetic data reads back from the host.
2. Run `/lootr decay` as an operator and check the refusal. Let an existing
   deadline expire with `replace_when_decayed = false`, then repeat in another
   copy with it enabled. Neither mode may remove or replace the holder,
   modify the snapshots, roll loot, or produce any loose item. If using the
   [roll observer](https://github.com/allenplay7/lootr-horizon/blob/81f29551b8705ac9e8d79da2a0e0d17c859a8310/docs/QA-STRUCTURE-POLICY.md), verify it is armed and use a
   separate pending vanilla chest as the positive control.
3. Fully restart with the unsupported data and deadline still present. The
   block must again remain unchanged after the tick and command paths. Check
   both players' items, the two saved claims and the ordinary shared diamond.
   Remove only the synthetic field and verify, on the corresponding copy,
   that the unchanged overdue deadline now removes or replaces the holder
   as configured without dropping or refilling loot. Recheck after another
   restart. Do not use a real save for these controls.

### Defer timed decay if a private claim cannot be read

Use two disposable copies of the stocked/depleted LAN fixture. In each,
use a converted Lootr barrel, disable refresh and keep a shared diamond
in a separate ordinary barrel. In the first copy leave
`replace_when_decayed = false`. Enable it in the second copy.

1. With both menus closed, change only one saved private slot's item ID to
   an unregistered ID, as in the [refresh registry fixture](#preserve-a-claim-when-its-item-is-not-registered).
   Confirm the synthetic ID reads back. Schedule decay and note the signed
   seed, absolute deadline, both claims and loose-item count.
2. Let the deadline expire. Both holders must keep their block type, facing and overdue
   deadline. Reopen as the unaffected player. Their own claim is unchanged,
   they receive no decay notice, and the ordinary barrel still shares the
   diamond. No item may spill or reroll.
   While the item is still unreadable, make an already placed comparator
   read the retained Lootr holder. With `power_comparators` initially true,
   reload false then true and require 1 → 0 → 1 without moving the comparator
   or manually updating neighbors. On a Lootr barrel, verify the unaffected
   player's open and close still update the barrel front. These updates
   must not rewrite any private slot, timer deadline, or seed.
3. Save, fully restart and repeat the checks with the same player identities.
   Restore only the synthetic slot's original ID in each disposable copy.
   The unchanged deadline must now remove the first holder and leave empty
   ordinary storage in the replacement copy. Neither may drop private loot,
   and both keep the shared control unchanged. Save and restart once more
   to check that both outcomes persist.

Immediate operator decay still intentionally deletes private claims and is
not a recovery step for an unreadable claim.

### Keep unfamiliar block-entity metadata through a decay deadline

Use only disposable copies of a converted single chest with a signed seed,
one stocked private claim and one depleted private claim. Keep a nearby
vanilla chest with one shared diamond and turn refresh off. Schedule decay
for the private chest, then add a synthetic field while both menus are shut:

```mcfunction
/data modify block 9 150 9 "fixture:add_on_state" set value {version:1}
```

1. Read that field back before counting the test. Let decay become overdue
   in one copy through its loaded tick and in another copy through a player
   interaction with `perform_decay_while_ticking = false`. Repeat both routes
   with and without `replace_when_decayed`. In each case the original holder,
   signed seed, metadata and deadline must remain. Both players can inspect
   their own claims, and the elapsed deadline must not send a completion notice.
2. Save, stop the host process and restart. Recheck the raw field, the exact
   saved deadline, both claims, the ordinary diamond and absence of loose
   items. Only the stocked owner should be able to take their one emerald.
   Reopening either spent claim must not give another.
3. In a separate unarmed copy, turn on `start_decay_while_ticking` and
   check that neither a tick nor an ordinary private open arms decay while
   the field is present. A clean holder with the same config still arms.
4. Back on the overdue copy, remove just the synthetic field. The **original**
   deadline may now remove or replace the holder as configured, with no
   private item drops. Restart and verify the resulting block and counts.

This protects unfamiliar saved fields exposed to the two decay paths,
not data the host keeps outside those snapshots. Explicit operator decay
is still intentional removal and is not a substitute for this check.

Repeat with an unreadable value in a recognized field instead of adding a
new field. For example, write `lootr_refresh_at: "fixture-unknown"` while
refresh is disabled and decay has a valid deadline. The overdue decay must
leave both claims and both raw timer fields intact on tick and on player
interaction. Also check an NBT Int instead of Long for the saved generation or
seed, or a compound instead of a string for the loot table or title. To
recover on the disposable copy, restore only the affected field. Do not
change the original decay deadline. Normal expiry should then finish without
paying out or dropping private items.

## Start an eligible refresh from a loaded tick

Run this on the pinned Horizon build with the [fixture data pack](../tests/fixtures/custom-loot-pack)
in a new disposable LAN world. Use the same two Survival profiles throughout.
This is the opt-in Horizon equivalent of [Lootr's provider tick starting refresh](https://github.com/LootrMinecraft/Lootr/blob/fef3d548482ce08ba43fa9acaeaac71bc842e9ed/common/src/main/java/noobanidus/mods/lootr/common/impl/DefaultLootrAPIImpl.java#L155-L193).

1. With both durations zero, open one pending `lootr_qa:chests/sample` chest
   and one `lootr_qa:chests/overflow` chest as both players. Keep the host's
   sample emerald in the private menu and let the guest remove theirs. Prepare
   a second unopened sample chest with `/lootr prepare <pos>`. Use different
   signed seeds and keep a shared diamond in an ordinary vanilla barrel as a
   control. For save-upgrade coverage, create only the two claimed holders in
   a disposable v0.4.3 instance. Stop it and install the candidate with both
   durations still zero, then use its `prepare` command for the unopened
   control. Keep the original fixture profiles.
2. Set `refresh_ticks = 240`, `refresh_all = false` and
   `refresh_loot_tables = lootr_qa:chests/sample` while leaving
   `start_refresh_while_ticking` at its default. Let config reload, then tick
   the world. With nobody opening a new menu, no deadline should appear.
3. Freeze ticking and enable `start_refresh_while_ticking = true`. Once the
   config has reloaded, advance through the first loaded block-entity tick.
   Check `/lootr status <pos>` without reopening either chest. Only the
   previously claimed sample should have a refresh deadline. Its two claims
   and any active menu should be unchanged. The unselected and unopened
   holders should still have no deadline, as should the ordinary barrel.
4. Save and stop the host before the deadline. Restart with the same save,
   profiles and package, and confirm the saved deadline did not move. Open
   the host's stocked private menu without withdrawing anything. At the
   deadline, check that both private claims clear, the host's menu closes,
   no items drop and the signed table seed is unchanged. Advance at least
   another 240 ticks without opening the chest. It must not start a new timer
   while there are no claims. The other holders and shared diamond must be
   unchanged.
5. Turn off the background option but leave the duration and selector on.
   After expiry and a restart, open the selected chest as both players.
   Verify one new emerald per player,
   no repeated refill within a claim, and that taking one emerald does not
   change the other player's inventory. Check that normal open-time scheduling
   still arms a refresh. Keep all test items within this disposable save.

For the active-menu checks, use a second operator or a control socket to
drive config reload and ticks. A unit test additionally covers a staged but
unconfirmed claim and rejects unknown saved slot and timer layouts without
writing a deadline.

## Start an eligible decay from a loaded tick

In a new disposable LAN fixture, make two separate pending barrels with the
sample and overflow tables, plus a stocked ordinary vanilla barrel and a
prepared but unclaimed sample barrel. With automatic timers disabled, let
both players claim each of the first two barrels. Keep one owner's sample
loot stocked and the other owner's claim depleted. For the upgrade case,
make both claims in a disposable v0.4.3 save before installing the
candidate and preparing the unclaimed barrel.

1. With refresh disabled, enable `decay_ticks = 240`,
   `decay_all = false`, and `decay_loot_tables = lootr_qa:chests/sample`.
   Leave `start_decay_while_ticking` off. Check that no deadline appears
   while the barrels tick and nobody opens a new menu.
2. Enable `start_decay_while_ticking = true` without reopening any barrel.
   At the first loaded tick after config reload, only the claimed sample
   should gain a deadline. Its signed seed, both claims and any existing
   window must be unchanged. The excluded, prepared and ordinary barrels
   still have no deadline.
3. Save and fully restart before expiry. Turn the tick-start flag off and
   clear the selector while keeping the duration positive. Confirm that
   the original absolute deadline survives. At expiry, the selected holder
   should decay without a reopen, with no private drops and no change to
   the other holders or the shared vanilla stock. Repeat this fixture
   with `replace_when_decayed = true` and verify the empty vanilla
   replacement. Save and restart once more to verify the result persists.

Use a separate copy for the [unreadable item control](#defer-timed-decay-if-a-private-claim-cannot-be-read).
An unregistered item or mixed shared data present before arming should
leave the holder with no new tick-start deadline. A holder that becomes
unreadable after arming must keep its existing deadline until repaired.

## Defer expiry until a player interacts

Start a new disposable LAN world with two Survival players, two converted
sample barrels with separate claims, and an ordinary barrel with one shared
diamond. Keep one stocked and one depleted claim in each Lootr barrel.
Set both durations positive and both `*_all` selectors false, with empty
selector lists. Turn off `perform_refresh_while_ticking` and
`perform_decay_while_ticking`. Use the manual schedule commands to put
only a refresh deadline on one barrel and only a decay deadline on the other.

1. Let both deadlines pass without reopening or clicking either private
   menu. If a player left a window open, it must stay open and its inventory
   must stay unchanged. Record both overdue absolute deadlines and signed
   seeds. Restart and confirm both saved deadlines, both claims at each
   barrel and the shared diamond stayed unchanged.
2. In one disposable copy after restart, open the refresh holder. This
   should execute the overdue refresh once, give its private completion
   notice, and offer each owner one independent new emerald. Reopening
   an exhausted new claim must not refill it. Record the loose-item count.
   Open the other holder to exercise decay. It should not open a private
   menu, and no private items should spill. Repeat with timed replacement
   enabled to check the empty ordinary replacement.
3. In a separate copy before any private action, re-enable tick refresh
   only. It should process the saved refresh on the next loaded tick while
   the other holder stays overdue. Re-enable tick decay and verify it then
   processes the original deadline. No reschedule is needed. Ordinary
   shared storage and item counts must remain correct across another
   full restart.

## Preserve unknown claim layouts at refresh expiry

Use a new disposable LAN world on the pinned host. Disable decay and the
background start option. Keep refresh enabled with a long enough deadline
to prepare the fixture, then freeze ticking. Use the one-emerald sample
table above. Let the host keep a stocked private claim and let the guest
spend theirs. Keep a diamond in an ordinary vanilla barrel as a shared
control. Never introduce synthetic data into a real save.

1. With both private menus closed, copy their saved NBT and the signed seed.
   Use the [unknown slot](QA-PRIVATE-OVERFLOW.md#refuse-an-unrecognized-slot-without-changing-the-save)
   setup on just the host's claim. Confirm the synthetic data reads back.
   Set a deadline with `/lootr schedule-refresh <pos>`. Record it and the
   number of loose items. In a separate copy, repeat using the
   [ambiguous owner spelling](QA-PRIVATE-OVERFLOW.md#refuse-two-spellings-of-the-same-saved-owner)
   setup instead.
2. Reopen the guest's spent claim and keep that menu open through expiry.
   The menu must stay open and depleted. Both saved claims, the original
   deadline, the generation and the seed must stay unchanged. Reopen as the
   guest after expiry and check they get neither a new item nor a refresh
   completion notice. The host's unreadable claim must not open or reroll.
3. Save and fully restart with the data still present and the deadline
   overdue. Repeat both private open checks and confirm the shared barrel
   and loose item count are unchanged.
4. Remove only the synthetic slot or restore only the canonical spelling in
   the disposable fixture. Advance a tick without rescheduling. The same
   deadline must now clear both claims once, close the guest's active menu,
   and preserve the table, seed and shared barrel without dropping anything.
   Stop and restart before reclaiming. Both players should receive exactly
   one new emerald on the next open, independently. Repeat opens must not
   refill either spent claim.

### Preserve a claim when its item is not registered

Use a separate copy of the LAN fixture. With both menus closed, use the
operator's block-data command to replace only the stocked fixture slot's
`id` with `"fixture:old_relic"`, an item ID not registered in the test
instance. Keep its count and the original emerald slot snapshot. For example,
after substituting the fixture holder's position, owner key and slot:

```text
/data modify block <pos> lootr_player_<owner>."<slot>".id set value "fixture:old_relic"
```

Run the same expiry and restart checks above. Require the synthetic ID to
read back unchanged after the overdue tick and process restart. The guest
must keep their spent claim and receive no completion notice. The ordinary
diamond stays shared. Restore only the original ID in this disposable save,
without moving the deadline, and verify both claims refresh once with no
loose items or repeated refill. As a selector control, restart with
`refresh_all = false` and all refresh selectors empty while the invalid ID
and overdue deadline are still present. The old deadline must survive that
restart and expire after repair. A later open must not arm a new automatic
refresh on the excluded holder. A Rust regression additionally models
restoring the item's registry entry at process start without editing the
saved slot. It also covers a registered item whose damage component cannot
be decoded.

### Preserve an unreadable saved generation at refresh expiry

Use a fresh disposable world with the one-emerald test loot table,
`refresh_ticks = 10000`, and `decay_ticks = 0`. Use two distinct players.
Have both open an east-facing Lootr barrel made from the pending test table
with seed `-771L`. Only the first player takes their emerald. Keep an ordinary
chest containing a single diamond nearby without opening it.

1. Freeze ticks and use operator NBT edits on the disposable barrel only:
   `data modify block <pos> lootr_generation set value "fixture-future-generation"`
   and `data modify block <pos> lootr_refresh_at set value 1L`. Confirm the
   literal string, overdue Long deadline, the first player's empty saved
   claim and the second player's stocked claim. Unfreeze. Both claims and
   metadata must survive loaded ticks and fresh opens. Have the first player
   attempt to withdraw again. Their inventory must remain at one emerald.
2. Flush the save, stop the host, restart and reconnect both identities.
   The first player still cannot take another emerald. The second player can
   take their original one exactly once. The String generation and Long
   deadline must still be present, with both claims now spent.
3. Replace **only** the malformed generation with a valid test value `42L`.
   Do not reschedule. The existing overdue deadline should finish once and
   advance the generation to `43L`. Reopen and take the one newly scheduled
   refill per owner. Save, stop and restart again. Each player should still
   have exactly two emeralds total, with no repeat payout. The barrel must
   retain seed `-771L`, the ordinary chest must still hold one diamond, and
   there must be no loose items near either container.
4. Repeat in another disposable world with
   `perform_refresh_while_ticking = false`. The test in step 1 must remain
   blocked even on open. After repairing the Long in step 3, only interaction
   should consume the saved deadline. The other player's stale menu must not
   award loot from the previous generation.

A legacy holder with no generation is still allowed to refresh. An existing
non-Long generation is different. It blocks automatic arming and expiry and
remains untouched for repair. The explicit operator commands and save layout
have not changed.

### Refuse a bulk reset when any private claim is unreadable

Run the one-emerald disposable fixture with automatic timers disabled. Two
players open a converted barrel. Only the first withdraws an emerald. Keep
both windows open and use operator NBT editing to add a synthetic slot `"27"`
under the stocked player's saved claim. Leave the other claim intact. Record
both claims, the generation value, signed seed, and any saved timer fields.

1. Run `/lootr reset-all <pos>`. It must return a general refusal without
   printing the malformed value or either owner's details. Neither claim,
   timer nor generation changes, and neither window closes. Flush, stop the
   host and reconnect both identities. The unreadable slot and the first
   owner's spent claim must still be stored.
2. Remove only the synthetic slot. Open with both players and verify that
   the stocked owner receives their one original emerald, while the spent
   owner receives nothing. Set the saved generation to a synthetic String
   and repeat `reset-all`. The same refusal must leave both spent claims and
   both windows in place.
3. Repair only the generation to `42L`. The same command now succeeds,
   closes both windows, advances the generation to `43L`, and keeps the
   table, seed and timers. Reopen and take the new single refill per owner.
   After a second restart, neither owner can take another item and each
   still has two emeralds. A separate ordinary chest must keep its one
   diamond and no loose items should appear.

Only use these NBT edits on a disposable fixture. A legitimate `reset-all`
on readable claims still deliberately allows fresh loot.

### Close both private windows when an interaction decays the holder

Use a new disposable LAN copy of the two-player trapped-chest fixture.
Disable refresh, enable decay, and set `perform_decay_while_ticking = false`.
Keep a separate ordinary barrel with one shared diamond. Before decay, put
one emerald in the host's saved slot and let the guest take theirs.
Record the exact item and loose-entity counts.

1. Open both players' private menus and verify the trapped signal is 2.
   Let the original deadline pass with both menus open. Freeze time and
   confirm the holder and its claims are still there. Have the host click
   their stocked slot. The click must remove the holder, close **both**
   old windows before ticking resumes, and transfer no items. The old
   trapped signal must clear.
2. Repeat in another disposable copy with the guest's menu open, this
   time triggering decay by having the host open the holder after the
   deadline. Run both cases with default removal and with
   `replace_when_decayed = true`. With replacement, check the new block
   has its original facing and ordinary vanilla storage, with no saved
   Lootr claims and no pending loot table.
3. Save and restart both outcomes. The removed holder must stay gone,
   or the replacement must reopen as an empty shared chest for both
   profiles. Player inventories and the ordinary barrel's diamond must
   match their pre-decay counts, with no extra emeralds or loose items.

### Expire a refresh from a player action while another menu is open

Use a new disposable LAN world with two Survival profiles, the one-emerald
sample table, a Lootr trapped chest wired to adjacent dust, and an ordinary
barrel holding a shared diamond. Enable refresh with a long delay and
disable decay. Create both claims, leave the host's emerald in its private
slot, and let the guest spend theirs. Record the signed seed and item counts.

1. Open both menus so the dust reads 2. In the frozen disposable world,
   set only `lootr_refresh_at` to a past game tick using an operator control
   socket or console. Read back that the deadline is overdue **and the
   old claims are still there**. If either claim has already expired, the
   block-entity tick got there first and this is not an interaction test.
2. Click a private slot in the host's stale menu before ticking resumes.
   The expired inventory must not transfer its item. Both old menus close,
   both claims clear, and the dust returns to zero. The shared diamond and
   loose item count stay unchanged.
3. In a fresh copy, leave just the host's menu open when setting the
   overdue deadline. Have the guest open the chest to process expiry.
   The host's old window closes, the guest's **new** private window remains
   open, and the dust settles at 1. The guest sees one fresh emerald but
   none from the previous claim. Closing the guest's window drops power
   to zero.
4. Save and fully restart before claiming again as the host. Verify both
   owners can take one item from the new generation, with no further
   refill on repeated opens, and that the ordinary barrel and signed
   seed are unchanged.

### Preserve an unreadable deadline across private opens

Use a disposable copy of the stock/depleted two-player fixture made with
the downloaded v0.4.3 release. Seed a nearby ordinary barrel with one
shared diamond. Open the copy on the candidate with both durations
positive, both tick-start options enabled, and notifications enabled.

1. With both players' menus closed, freeze the world, record the two
   claims, player item counts and signed loot seed, then use the operator
   console to write synthetic values `lootr_refresh_at: 1` (NBT Int,
   no `L` suffix) and `lootr_decay_at: "fixture-unknown"` (NBT String)
   to the converted holder. Read both values back before proceeding.
   `/lootr status <pos>` must show both as unreadable, not disabled, and
   must not print the raw values. A guest without operator permission
   must not be able to replace either timer.
2. Open the holder with both players and advance past both configured
   durations. The stocked player still sees their original stack and the
   depleted player sees none. Neither player should get a timer notice.
   Confirm the two exact timer tags, both claims, seed, inventory counts
   and loose-item count have not changed. Save, fully restart and repeat
   the open and tick checks.
3. Run `/lootr schedule-refresh <pos>` as operator while frozen. Only
   the refresh record should change, to a Long at current game time plus
   the configured duration. Both claims and the unreadable decay record
   must remain intact. Advance to that deadline and verify one refresh.
   After confirming it fired, restart with refresh disabled before
   opening again. Each owner can now withdraw one fresh emerald and
   repeated opens cannot refill it. Verify exact pickup counts, no loose
   loot, the unchanged unreadable decay tag and seed, and the ordinary
   barrel's one shared diamond.

In a separate copy remove only the refresh key instead of replacing it
with the synthetic value. Opening must start a normal refresh without
replacing the unreadable decay record.
