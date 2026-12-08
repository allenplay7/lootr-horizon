# Disposable-world check for private Lootr advancements

Use the Horizon 26.3 revision in [the manifest](../horizon-mod.toml), two real players
with different UUIDs, and a new isolated installation and save. Disable Lootr timers.
The same candidate and Horizon build should be installed on both clients. Copy the
[one-emerald data pack](../tests/fixtures/custom-loot-pack) into the disposable world's
`datapacks` directory and confirm it is enabled.

## Upgrade and verify owner-only feedback

1. With v0.4.3 installed, create a loot-table chest at a loaded position:

   ```mcfunction
   /setblock <pos> minecraft:chest{LootTable:"lootr_qa:chests/sample",LootTableSeed:-1234567890123L}
   ```

   Player A opens it and takes the emerald. Player B does not open it yet. Save, stop the
   game and install the candidate before reopening this same disposable save.
2. Before either player uses a Lootr container, verify that both identities are online,
   neither has `lootr:1chest`, and the chest is still converted with its original seed.
   Check progress on the server without granting it, for example:

   ```mcfunction
   /execute if entity @a[name=PlayerA,advancements={lootr:1chest=true}]
   /execute if entity @a[name=PlayerB,advancements={lootr:1chest=true}]
   ```

   Substitute the actual player names. A false result must be a valid query, not an unknown
   advancement error.
3. A reopens the converted chest. Their empty menu stays empty, their advancement tab
   shows the Lootr root and chest progress, and their client sees the chest toast with
   readable text. B has no change in progress, sees no toast, and receives no announcement.
   A closes and reopens the menu. It still shows no loot, with no repeat toast or chat.
4. B opens that same chest and sees exactly one emerald in their own claim. Verify only
   B receives the toast for this open. Both players now have the root and chest
   advancements. B takes the emerald and tries the empty slot again. Neither player may
   gain a second emerald from this chest. Stop and restart the server with menus closed.
   Verify both players' advancements, items and empty claims persist with no repeat toast.
   Repeat with the roles swapped on a separate chest to check that slot updates reach
   both the integrated host and the remote guest.

## Verify the mapping and vanilla controls

Place a trapped chest, barrel, and shulker box using the same pending loot table. Use
one instance of each at a distinct position. Have only A open them, then verify the
matching advancement for each and no other new advancement:

| Eligible vanilla container | Advancement |
| --- | --- |
| Trapped chest | `lootr:trapped_chest` |
| Barrel | `lootr:1barrel` |
| Shulker box | `lootr:1shulker` |

Before that step, open a **separate** ordinary barrel with a manually placed item as B.
It must remain vanilla shared storage, and B must still have no `lootr:1barrel`. As a spectator, B may try interacting with a converted container, but a denied personal
menu must not grant its criterion.
Repeat on a fresh disposable world with no other advancement packs to verify root and
child progression from the first successful Lootr open. Record the pinned build, package
checksum, server advancement queries, both client observations, and inventory counts.

## Verify count milestones through reset, refresh and restart

Use a separate disposable world for this check, or count new first opens from a
known starting total. The registered `lootr:looted_stat` is per player. An
operator can create an objective for observation without displaying it:

```mcfunction
/scoreboard objectives add lootrqa minecraft.custom:lootr.looted_stat
/scoreboard players get PlayerA lootrqa
/scoreboard players get PlayerB lootrqa
```

Create the objective before the first qualifying open. No score set yet is
equivalent to zero for this observation. Do not display the scoreboard to guests.

To record both sets of scores and awards at a checkpoint, name the world
`lootr-qa-advancement-<suffix>`, use English command output, and leave only
the named guest connected. Use the host's local JSON control endpoint.

```powershell
python tools/check_advancement_progress.py --ctl C:\Horizon\horizon-ctl.exe --host-socket C:\Fixtures\adv-host.json --world lootr-qa-advancement-01 --guest LootrAdvGuest
```

Keep both players idle during each snapshot. The observer queries the registered
objective and advancement state without granting anything. An unknown objective or advancement fails the check rather
than looking like a zero score or an unearned award. Save its JSON at each
checkpoint. It does not inspect slots, render toasts, or prove a process restart.

1. Have A open nine distinct pending one-emerald chests and take the first
   chest's emerald. B opens only that first chest, takes their own emerald, and
   keeps count one. Ordinary storage or a refused menu does not change a count.
   Reopening the first chest must leave both claims empty and the scores at
   nine and one. Neither player has `lootr:10loot` yet.
2. A opens a tenth distinct chest. Confirm the score changes to 10, only A gets
   the milestone toast and progress, and B's score and advancements do not
   change. Compare inventory totals before and after the milestone.
3. Save and restart. Recreate the same two-player session and verify scores,
   empty claims, and earned progress persist without another toast. Use the
   disposable world to reset A's first claim by UUID and reopen it. Only A
   gets the intentionally reset loot and the score must stay at 10. Repeat
   after a configured refresh of that chest. A refresh can intentionally
   replenish both owners, but must not increment their distinct-open scores.
4. Continue opening distinct pending chests to verify 25, 50 and 100, with
   no milestone before its threshold and no additional item, XP or reward
   when it fires. As an upgrade control, the existing depleted v0.4.3 claim
   in the first fixture grants its type advancement but does not add a count.
5. In a fresh upgrade fixture, create two more claimed chests on v0.4.3.
   After upgrading, reset A's claim by UUID at the first chest. Enable
   refresh, run `lootr schedule-refresh` at the second chest and let it
   expire, all before either chest has been
   reopened on the candidate. Reopen each as A. The intentional fresh loot
   is available once, but neither old claim adds to A's first-open count.
   B's first opening of the same block still adds one if B never claimed it.

## Verify private timer feedback

In a fresh copy of the fixture, use two clients and set `refresh_ticks = 400`,
`decay_ticks = 800`, and `timer_notify_ticks = 450`. Repeat with the integrated
host and the remote guest as the opener. This is a visual check as well as a
server-side loot check.

1. A opens a new pending one-emerald chest. Only A sees the refresh-start
   action bar text, not a shared chat line. B opens the same chest while the
   timer is running. Only B sees a remaining-time notice, and both players get
   their own emerald. Take each emerald and confirm the private menus stay
   empty until refresh.
2. After a restart **before** the deadline, verify the deadline and both
   empty claims are unchanged, then check that a reopen shows remaining time
   rather than restarting the timer. When both deadlines are within the
   notification range, confirm only one notice is visible and it describes
   the earlier deadline. Tick-driven expiration and bystanders stay silent.
3. Set `timer_notify_ticks = 0` in this disposable world and verify the next
   qualifying open shows no timer action bar. Run the normal refresh and decay
   checks anyway. Refill only at the saved refresh deadline. There must be no
   shared loot, block drops from decay, or repeat milestone credit. Open a
   separate ordinary chest with a manually inserted item and confirm it has
   no Lootr message and still behaves as ordinary vanilla storage.

Rust fixtures also cover an expiry processed exactly by an open, including
decay priority when both deadlines are due. The client message contains only
the timer kind and time, never the loot inventory, owner, or block position.

### Check the two live action bars with Horizon control

Use English (US) in both disposable instances and name the save
`lootr-qa-timer-notice-<suffix>`. Start the host as an operator and open LAN
to exactly one guest. Place both players within reach of the target and close
their menus. The helper sets a different short action-bar control on each
client, opens the target as the named actor, verifies only that actor's
overlay changes, and checks fresh chat for leakage. It fails if either client
cannot see its positive control. It reads the live UI state without checking
rendered pixels, so the Windows visual check still applies.

```powershell
python tools/check_timer_feedback.py --ctl C:\Fixture\horizon-ctl.exe --host-socket C:\Fixture\host.json --guest-socket C:\Fixture\guest.json --world lootr-qa-timer-notice-a --guest LootrNoticeB --actor host --pos 9 150 9 --expect refresh-start
```

Close the host's menu and repeat as `--actor guest --expect refresh`. Compare
the returned seconds with the saved deadline. If timing out during a restart
check, use longer fixture durations so the deadline survives the restart.
Run the same helper with `--expect silent` after disabling notifications and
on the ordinary chest. It leaves menus open for the independent item checks.

## Verify ordinary container sounds

Use a separate fresh disposable world with both client sound sliders enabled.
Converted chests and trapped chests use the normal chest sound, and barrels
and shulkers use their own vanilla open/close sounds. A sound reports only the
public fact that a menu has started or stopped being viewed. It does not
distinguish full, depleted, new, or previously opened claims.

1. Before publishing LAN, open and close a converted container. Expect one
   positioned open and one positioned close sound on the integrated client.
2. On LAN, have A and B stand near the same converted block. A opens it and
   both hear the open sound. With A's menu still open, B opens theirs. There
   is no second sound on either client. A closes and both stay silent while
   B keeps their menu. The last close sounds once, even if it is caused by a
   disconnect. Repeat for all four kinds.
3. Take each client's own items and compare counts. After a process restart
   the container is silent until opened, a depleted menu is still depleted,
   and opening it plays the same sound. Check a nearby ordinary chest with
   a manually inserted item still follows the vanilla path.

The pinned level sound API routes through the LAN hub and does not play on
the integrated window. Lootr uses the vanilla positioned sound command on
the authority's level tick, outside an individual guest's menu callback,
so ordinary positional attenuation covers both clients. The cue is not saved
and does not transmit any private data. This does not add lid animations.

## Scope

The bundled advancements use vanilla artwork and toasts, no chat announcement, and no
item, XP, recipe, or function rewards. Reopening an existing claim can earn newly
installed advancement progress. The host saves and deduplicates completion using its
normal player advancement data. Logout, reset, and refresh do not clear advancement
progress. The trigger does not send a claim inventory or a player's UUID.
The first-open marker is separate from the saved claim and remains when
loot is reset or refreshed. A fresh roll is saved with credit pending. A
refused menu or slot update leaves the same roll and pending credit for
the next successful open. The new window starts without private items.
After the prior window's close hooks return, Lootr checks the current
container generation and sends only the opening player's current saved
slots. A claim reset before this check closes the empty window without
publishing the invalidated inventory or awarding progress. The mod saves
the completed marker before asking the host to award the
statistic, so a retry cannot count twice. This sequence is covered by the
Rust save-state tests. A legacy claim is recorded without award on reopen,
reset or refresh. If an older build destroyed the claim before the upgrade,
its save does not carry enough history to distinguish it from a first open.
Scores are normally per player. An operator who explicitly displays a
stat-backed scoreboard can share the count, but it never shows anyone's
inventory or identifies individual containers.

Java Lootr also ships archaeology, social, and other special advancements.
Their triggers and some underlying gameplay are still unported. The
Horizon 100-open milestone does not grant Java's trophy. Java's
`custom-map` is a dimension conversion job tracked in
[#17](https://github.com/allenplay7/lootr-horizon/issues/17), not a filled-map item.
This port uses an action bar for timer notices and does not provide Java's
optional timer toast. Players can instead [mute and restore their own notices](#check-personal-timer-notice-preferences)
with a persisted per-world preference. A first new claim sends a brief local spark
to that opener. This is not Lootr's ambient unopened or refreshing particle field.
Per-viewer skins and persistent visual markers are still unsupported. Shared block textures are unchanged.

## Check the private first-claim spark

Start two Horizon clients on the pinned build with `--game-tests` and capture
separate logs. For WebAssembly, look in each disposable game directory under
`horizon-mod-data/lootr/qa-first-claim-cues.txt` instead. Use a separate game
directory per client, and compare receipts before and after a restart because
this file survives process exits. In a new disposable LAN world, place a pending chest with the
[one-emerald fixture](../tests/fixtures/custom-loot-pack) and stock a separate
ordinary barrel with a diamond. Keep both players nearby. Do not use a real world.

1. Let each player open the converted chest for the first time while the other
   watches. Only the opener's log should show `Lootr first-claim cue` with the
   dimension, chest position and `submitted 4`. Each player should see a short
   burst in a rendered client with normal particle settings. Taking an item is
   not required. Leave the host's emerald and have the guest take exactly one.
2. Reopen after closing the menu. Neither client should report a second cue.
   Restart the host and repeat. The guest's claim should still be empty, the host
   should still have one private emerald, and neither should get another cue.
3. Check the barrel remains vanilla with exactly one diamond and no cue.
   There should be no loose items or extra withdrawals. Repeat on a disposable
   copy of a v0.4.3 save. Old claims should not acquire a retrospective cue.
4. Repeat with a client whose Lootr build lacks the optional channel. It should
   still connect and receive its own loot normally. There is no fallback world
   particle broadcast when that client cannot receive this cosmetic cue.

Headless logs confirm recipient scope and local submission, not rendered visibility.

### Check the client-only particle preference

Upstream's [client particle settings](https://github.com/LootrMinecraft/Lootr/blob/fef3d548482ce08ba43fa9acaeaac71bc842e9ed/fabric/src/main/java/noobanidus/mods/lootr/fabric/config/ConfigManager.java#L388-L395)
control its ambient effects. The Horizon option controls only this port's
first-claim spark. Horizon's [client config watcher](https://github.com/Cha0sCollective/Horizon/blob/0b14f8acfd97fa2c750e42795249dcc981178ca4/crates/horizon-client/src/game/modding/native_configs.rs#L186-L205)
loads the window's own config and checks for changes while it runs.

1. In separate disposable client directories, leave the host at the default
   and put `first_claim_particles = false` in the guest's
   `config/lootr-client.conf` before launch. Start with zero emeralds in
   either player's inventory, three fresh pending chests from the one-emerald
   fixture, and an ordinary barrel with one diamond. Enable `--game-tests`
   for both clients and snapshot the receipt counts.
2. Have the host open the first chest and leave its emerald. The host's own
   receipt increases by one at that position. The guest then opens it and
   takes exactly one private emerald. Neither client's count changes on
   the guest's open, but the guest still gets their first-open credit. The
   host's emerald remains private and the ordinary diamond remains shared.
3. Edit only the guest file to `first_claim_particles = true`. Wait for a
   client config reload (at least two seconds with the client running).
   Reopen the spent claim and require no cue, then open the second chest
   as the guest. Only the guest's count increases, by one at the new
   position. Take its one emerald. Toggle the setting off again, wait for
   reload, then add a duplicate key. The malformed edit must keep the
   previous valid off state. Restore a single valid false value before restart.
4. Fully stop both clients and the host. Restart the disposable world and
   rejoin with the same identities. The guest still has two emeralds, sees
   both spent claims remain empty, and gets no spark from opening the third
   chest for the first time with the setting still off. The ordinary barrel
   still contains the one shared diamond and no loose items appeared.
   Repeat with both package formats. A copy of a published v0.4.3 save
   should not get retrospective sparks or claim credit for existing claims.

A malformed startup file uses the default. A malformed live edit keeps the
last valid setting. This option is never sent to the server and does not
change the recipient or contents of the optional first-claim packet.

## Check personal timer notice preferences

Use the pinned Horizon host and two clients in a **disposable** world with
`refresh_ticks = 3600`, `decay_ticks = 7200` and `timer_notify_ticks = 7200`.
Keep the guest at permission level 0. Use the [two-client action-bar check](#check-the-two-live-action-bars-with-horizon-control)
with a fresh control message for each client before each tested open.

1. With no preferences saved, check that both players report enabled. Have the host
   open a pending one-emerald chest, see the normal refresh notice, and leave the
   host's emerald untouched. Record the saved refresh and decay deadlines.
2. The guest runs `/lootr notices false` and confirms their preference is muted.
   Attempts to add the host as a command argument must fail. The host still reports
   enabled. Verify the guest sees a silent open, receives their own one emerald,
   and leaves the host's claim and both deadlines untouched. The host still sees
   the refresh notice on their next open.
3. Save and fully restart the host. Reconnect both identities. Verify that the
   guest remains muted, the host still gets their own refresh notice, and the loaded
   guest claim is empty. Have the guest run `/lootr notices true` and reopen to
   verify the notice immediately returns, without changing the spent claim.
4. Confirm that the host still has one private emerald, the guest has exactly one
   in their inventory, and an ordinary stocked barrel still contains just its
   original diamond. No loose loot should appear. Finally, restart with
   `timer_notify_ticks = 0` and verify that an enabled player also opens silently.

Repeat from a disposable copy of a v0.4.3 fixture to verify that an older player
without a preference still defaults to enabled, and that installing this build or
changing the preference does not modify a previously saved claim.

## Check the advancement and sound draft with the conversion fix

Use the [conversion fix in PR #35](https://github.com/allenplay7/lootr-horizon/pull/35) together with this draft. The old vanilla roll that could occur during the block replacement must be gone independently of the first-open accounting. Install the [structure fixture and rearming observer in PR #34](https://github.com/allenplay7/lootr-horizon/pull/34) in a new disposable seed-42 world with normal terrain. Launch the pinned host with `--game-tests`. Capture a separate host log per process. Keep the ordinary controls outside any Lootr block.

1. Let a hopper at `9 26 9` fill from the generated chest at `9 27 9` without opening that chest. The first log must contain the observer's `armed chunk=0 0 new=true` marker and exactly one genuine vanilla fill at `9 27 9`. The hopper must still get one emerald. Prepare safe platforms and place pending chests, trapped chests, barrels and shulker boxes at `x=9, z=9` and Y=150, 95, 85 and 75 respectively. Give each the buried-treasure fixture table and signed seed `-1234567890123L`.
2. Add the undisplayed `lootrqa` statistic objective on the host. For each pending target, let A open it while B waits nearby. Only A should earn the relevant type advancement and one distinct-open point. Let B open a separate claim before A closes. Both clients should get one positional open sound on the first open and one close sound when the last viewer leaves. Intermediate opens and closes do not add a sound. B should collect exactly four emeralds in total while A leaves all four private rolls untouched. Verify no fill observation at any converted target.
3. Have B open a distinct ordinary barrel with a manually inserted diamond. It must stay vanilla and cannot add a Lootr statistic point. Let A open six more distinct pending chests. At nine, neither player has the 10-open advancement. At ten, only A has it. The host and guest's inventories must not gain a reward.
4. Save, stop the host process, and reconnect the same identities. Confirm the saved-chunk arming marker before expecting no further shared rolls. Check scores of 10 and 4, the earlier awards, the signed metadata, and both players' original claims. Let the guest reopen a spent claim, then disconnect with the menu open. They must gain no item and the host must get just one last-close sound. The ordinary stock and original hopper item must be unchanged.
5. Repeat from a **copy** of a separate v0.4.3 disposable save with one retained claim and one spent claim. The first successful reopen can earn the matching type advancement, but neither old claim may add a distinct-open point or reroll. A genuinely new claim in the upgraded save should add one. Verify no changes to the ordinary inventory or counts beyond the items explicitly taken.
## Verify that a newer vanilla click keeps its menu

Use a new disposable LAN world with the pinned Horizon 26.3 build. Give two
nearby, separate vanilla chests different deterministic data-pack tables. Set
the first table to one emerald and leave it convertible. Set the second to one
diamond and add its table ID to `loot_table_blacklist`. Use Survival and empty
inventories. On the remote guest, stand within normal range of both chests
without anything between the player and either target.

Launch the remote client with `HORIZON_TICK_SCRIPT` set to a new path such
as `input.json`. In a setup with the emerald chest at `9 150 9`, the diamond
chest at `12 150 9` and the guest at `11.5 150 11.5`, send the two actions
on consecutive client ticks. The `stop` line clears only the automation's
pending wait for the first reply so the second action can run. Write the JSON,
create its sibling `input.go`, and wait for the matching name in `input.done`.

```json
{"name":"two-block-clicks","ticks":12,"steps":{"1":["interact 9 150 9"],"2":["stop","interact 12 150 9"]}}
```

The second block must remain vanilla with exactly one diamond and no pending
table. That table consumption proves the later click reached the host. After
the conversion delay, the guest must still see the diamond menu. The first
block should have its original signed table seed but no guest claim or
first-open credit. Neither player should receive an item from these clicks.

Close the vanilla menu and explicitly open the first chest. The guest takes
one emerald. The other player must still have their own untouched emerald
in that chest. Save and fully restart the host, then reconnect both players.
The guest still has one emerald, their claim stays empty, the host's claim
remains stocked and the ordinary chest still shows one diamond. There must be
no loose items.

### Verify a newer vehicle menu supersedes the queued chest

Repeat in a new copy of the setup, before either player has used the emerald
chest. At the second target, use a stationary vanilla chest minecart instead
of a chest. Put it on a supported rail with a diamond in slot zero and no
pending table. Confirm the remote guest can reach both targets unobstructed.

With the cart centered on the rail at `12.5 150 9.5`, aim above that rail
into the cart. First check that these aim coordinates open the cart with a
normal right click, then close it without taking the diamond. Adjust the
coordinates if it has moved. The tick script uses the pinned game's raw
`look-at` and mouse commands, not the external `interact-entity` helper.
Capture the guest's screen after the script reaches its `.done` marker.

```json
{"name":"chest-then-cart","ticks":12,"steps":{"1":["interact 9 150 9"],"2":["stop","look-at 12.5 150.45 9.5","mouse right click"]}}
```

The cart's menu must open and stay on screen with its diamond. Neither player
has gained an item. The first block is now Lootr and keeps its pending table
and signed seed, but the guest has no saved claim or first-open credit. If the
cart never opened, the test did not exercise the menu handoff. A provider
already denied by another hook is not accepted as the cart control.

Close the cart, explicitly open Lootr and take the guest's one emerald. Have
the host open the same chest and leave their own emerald untouched. Fully
restart the host and reconnect. The same two claims must remain spent and
stocked respectively. Check that the ordinary cart still has its single shared
diamond by taking it on the host and opening the cart on the guest. The cart
must stay vanilla, the guest must see an empty slot, and there must be no extra
emeralds, diamonds, or loose items. This checks menu ordering, not personal
loot for vehicles.

### Verify another mod's committed menu supersedes the queued chest

Repeat the same disposable two-player setup with the standalone
[storage probe](QA-AUTOMATION-PROBE.md) installed alongside Lootr and
`--game-tests` enabled on the host. Temporarily give the guest operator
level 2 in this fixture. Run `/lootr-menu-handoff-probe` as that guest
without touching either chest to confirm it opens a one-row empty window
titled **Lootr handoff control**, then close it. This command opens a
native SDK menu for its caller. It grants no items and writes no blocks
or claim data.

Arm a fresh guest tick script before the first open of the emerald chest.
The second step sends the fixture command without opening chat or clicking
another block.

```json
{"name":"chest-then-mod-menu","ticks":12,"steps":{"1":["interact 9 150 9"],"2":["command lootr-menu-handoff-probe"]}}
```

The guest must receive the probe's `PASS` message and still see its empty
control window after the script completes. The Lootr block is converted,
but the guest has no claim or first-open credit and neither player has
gained an item. After closing the probe, rerun the explicit Lootr open,
withdrawal and restart checks from the cart fixture with an ordinary
stocked chest as the separate vanilla storage control.
Do not ship or keep the probe in a normal installation.

### Keep a newer menu opened for a second player during the first callback

In another disposable fixture, install the storage probe and enable
`--game-tests` on the host. Use two pending sample-table chests at separate
positions and keep one stocked vanilla barrel nearby. Before either click,
freeze game time and run `/lootr-menu-race-probe <first> <second>` as an
operator. With time frozen, each player right-clicks their own chest. Both
must convert and preserve their seeds without giving out a claim or opening
a window yet. Confirm the two clicks landed at the same game time.

Step the host forward through the shared deadline. In the first Lootr
window's committed-open callback, the one-shot probe opens a newer empty
window for the other player. The receiver must get the probe's `PASS`
message, keep that newer window and have no private claim yet. Which player
opens first is immaterial. After closing the windows, both players may
explicitly open their respective converted chests and take one emerald each.
Restart the same disposable world and reopen both claims. Neither can refill
or drop items, and the ordinary barrel must keep its original stock.

### Check the occupied barrel appearance

Use two distinct players in a disposable LAN world. Set an east-facing vanilla
barrel with the fixture's pending emerald table and a signed seed. Put another
ordinary barrel with one diamond nearby.

1. Open the pending barrel with the host. It should convert without changing
   facing or seed. Both clients should receive `open=true` on the Lootr
   barrel and show its open front.
2. Open it with the guest. Give only the guest their one emerald, then close
   the host's menu. Both clients should still see `open=true`. Disconnect
   the guest while still viewing. The host should now see `open=false`.
3. Save, stop the host process, and restart the same fixture. Reconnect the
   guest and check that the barrel starts closed, opens with the empty
   guest claim, and closes again. The host's original emerald must still
   be saved in their own claim. Neither opening nor closing spills items.
4. Open and close the stocked vanilla barrel. It should use its ordinary
   barrel state and retain its one shared diamond. Repeat the Lootr checks
   on a disposable copy of a v0.4.3 world. A barrel saved before the `open`
   property existed must start closed and retain its prior seed and claims.

The barrel's appearance represents current viewer presence only. It neither
displays nor persists an owner's claim history. It changes the barrel's front
model, not the lid collision shape or inventory.

#### Repeat the direct v0.4.3 barrel upgrade

Use two disposable separate installations on the pinned Horizon 26.3 host.
On the first, install the downloaded, checksum-verified v0.4.3 release. Create
a world named `lootr-qa-barrel-<suffix>` with the fixture data pack, a high
test floor at Y=149, and empty Survival inventories. In that new world use:

```mcfunction
/fill 4 149 4 17 149 16 minecraft:stone
/setblock 9 150 9 minecraft:barrel[facing=east]{LootTable:"lootr_qa:chests/sample",LootTableSeed:-1234567890123L}
/setblock 13 150 9 minecraft:barrel[facing=west]
/item replace block 13 150 9 container.3 with minecraft:diamond
```

Open to LAN on loopback. Join with a different player name and use profiles
that will retain the same UUIDs after the upgrade. Stand on opposite sides
of the east-facing barrel. Let the host open it and leave their emerald in
place. Let the guest take their own one emerald. Close both menus and record
the `released` checkpoint while both players are still connected. Then
disconnect the guest, save, and stop the host. Copy this closed fixture world into the candidate installation,
leaving the source alone. Restart the candidate with the copied world,
reopen LAN, and reconnect both fixture identities without bringing any
other items.

For each checkpoint, the read-only verifier reports the block state, seed,
and identities only after checking the exact claimed and ordinary item
counts and absence of ground drops. Run it with the same host and guest
profile names each time. It accepts only named disposable fixture worlds.
For `disconnected`, leave LAN open with no guest connected and omit
`--guest-socket`. At all other checkpoints connect the guest with
`127.0.0.1:<LAN port>` and wait for that client to load the world.

```powershell
python tools/check_barrel_upgrade.py --ctl C:\Horizon\horizon-ctl.exe --host-socket C:\Fixtures\barrel-host.json --guest-socket C:\Fixtures\barrel-guest.json --world lootr-qa-barrel-01 --guest LootrGuest --phase upgraded
```

Record each phase as it happens in order: `released`, `upgraded` (neither menu
open), `host-open`, `both-open`, `guest-only` (host closes), `disconnected`
(guest leaves while still viewing), and `restarted` (stop the host process,
reopen the saved candidate world, and rejoin without opening the barrel).
Repeat `restarted` after the guest opens and closes the still-empty claim.
The world name, original identities, east facing, signed seed and exact
item counts must agree with earlier checkpoints. Check the rendered barrel
front on both clients in the open and closed phases.

## Verify owner-only unopened hints

Install both candidate formats in turn in a new disposable Horizon 26.3
instance on the pinned host. Use two distinct Survival players, timers
disabled and the one-emerald table from the [fixture pack](../tests/fixtures/custom-loot-pack).
Keep an ordinary barrel with one shared diamond next to one prepared
Lootr chest. For diagnostics start both clients in game-test mode and
record only the new `Lootr unopened cue` lines or the separate WASM
`qa-unopened-cues.txt` receipts. First-claim receipts are independent.

1. With the default server config, keep both players within eight blocks
   for at least 100 running world ticks. Neither gets a cue. Set
   `ambient_unopened_particles = true` server-side and wait for the
   reload and the next sampled pulse. Both now get an unopened cue for
   the same chest and none for the ordinary barrel. Confirm zero saved
   claims and unchanged inventories.
2. Have only the host open and take their emerald. After the next pulse
   window, the host receives no more unopened receipts for that chest
   while the guest still does. Then drain the guest's one emerald.
   Neither receives another unopened pulse for that chest. Neither
   menu refills and the ordinary barrel still has the shared diamond.
3. Repeat on a second prepared chest. Before either opens it, turn off
   only the guest's `unopened_particles` and verify that the host still
   sees the hint. Re-enable it and move the guest beyond eight blocks
   or to another dimension. No new guest cue should appear until they
   return. A malformed live edit must leave both local particle
   preferences at their last valid values. Resetting one spent claim
   on the first chest enables its hint again only for that owner and
   must not issue an item by itself.
4. Stop the host after restoring both clients nearby. Restart with
   the same save and identities. Recheck the unopened second chest and
   both spent/reset controls, without opening any claimed chest.
   Check that neither inventory gained items, the seed and saved
   private slots did not change, and there are no loose items.
5. Repeat the spent-vs-unclaimed split on a stopped disposable v0.4.3
   copy. An older depleted claim is sufficient to suppress a cue with
   no history migration. An older client that declines the optional
   channel must still receive its loot and ordinary shared storage.

The port samples loaded holders roughly once per four seconds. Only holders
within eight blocks of a nonspectator in the same level enter that viewer's
64-candidate queue. The server checks range and holder identity again
before selecting at most one target per viewer per sampled tick.
It does not send another player's claim
status, synchronize inventory NBT, or persist a visual flag. This does
not reproduce upstream frustum culling or viewer-specific skins.

### Load distant holders without suppressing a nearby cue

Use a separate disposable LAN world with unopened hints on, timers off,
and two profiles. Seed a crowded, force-loaded area with enough converted
holders that more than 64 fall in the same sample phase. Keep these
holders beyond eight blocks of either player. Use a nearby target in the
same phase, with the host's saved claim depleted and no guest claim.
Using offsets in multiples of 16 from the target keeps the sample phase
the same and makes it easy to distribute the controls across loaded chunks.
Use the local cue receipts to check the guest gets the nearby unopened
hint during several full sampling cycles. The host should not get it.
Keep one diamond in a nearby ordinary barrel throughout the check.

Save and fully restart with the same loaded area and profiles. Repeat
the checks before opening the nearby target. The guest must be able to
take exactly one emerald, the host's claim must remain depleted, the
ordinary diamond must be unaltered, and no loose items should appear.
The cue should stop for the guest after taking the loot. If active users
occupy two dimensions, repeat with a separate converted holder and the
same geometry in the other dimension. A loaded holder in one dimension
does not consume the other dimension's candidate budget.

### Keep a separate cue budget for another nearby player

Repeat with two sites in the **same** dimension, more than 16 blocks apart.
Put at least 65 sampled converted holders within eight blocks of the first
player. Place and prepare just one holder of the same sample phase near
the second player, after placing the crowd. Keep an ordinary stocked barrel
near the second site. Compare only fresh local cue receipts over at least
three full cycles. Both players should receive their own nearby cues. The
crowd must not prevent the second player from getting a cue for their one
holder or send a cue for that position to the first player.

Keep the two areas loaded and restart the process. Repeat the same receipt
checks with the original UUIDs. The second viewer can take one private
emerald, after which their unopened hint stops. Clicking again pays nothing.
The first viewer has no claim at the second site, the ordinary barrel still
holds one diamond, and no loose items appear.


## Verify refresh and decay hints without exposing claims

Run on the pinned Windows host in two disposable copies of the one-emerald
LAN fixture. Use two Survival players and one ordinary barrel with exactly
one shared diamond. For diagnostic receipts run both clients in game-test
mode. The new receipts are `Lootr refresh-hint cue` and `Lootr decay-hint
cue`, with separate `qa-refresh-hint-cues.txt` and
`qa-decay-hint-cues.txt` files on WebAssembly. Count fresh receipts, not
old lines from a prior process.

1. Leave the guest unclaimed and have the host take their one emerald
   while both timers are disabled. Close the menu. Set
   `refresh_ticks = 2400`, keep decay and unopened hints off, and schedule
   refresh once as operator. With the timer-hint option still off, neither
   viewer should see a refresh cue. Enable `ambient_timer_particles` and
   wait at least one 80-tick sampling cycle. The host sees the refresh
   cue, and the guest sees none. Neither viewer gets an item from the cue.
2. Stop and restart the whole host before the deadline. Both viewers return
   with the same identities. Confirm the signed seed, original deadline
   and spent/unclaimed split, then repeat the visibility check with
   `refresh_particles = false` on only the host's client. No refresh
   pulses are rendered on that client until it is re-enabled. Advance
   past the actual expiry and verify there are no stale refresh pulses.
   When each player next opens, each gets one fresh private emerald.
   Neither can withdraw twice from the new claim.
3. Use the other disposable copy before any refresh expires. Enable decay,
   schedule it later than the refresh deadline, and keep both players
   in range. The host gets the earlier refresh cue and the unclaimed guest
   gets the shared decay cue. Schedule a fresh decay earlier than refresh
   (or at the same tick). Each viewer now receives the decay cue. Mute
   only the guest's `decay_particles` and check that the host still sees
   it. In a separate saved copy, set decay duration to zero with its old
   deadline still saved. That inactive deadline must not emit a cue or
   hide the host's future refresh cue.
4. With decay enabled again, let the selected holder expire. Once
   removed, it must no longer render a timer pulse, even if a packet was
   in flight. Check the ordinary barrel's one shared diamond, exact
   withdrawn emerald counts, and no extra drops before and after a
   process restart.

Each viewer receives at most one position-only hint per eligible sample. The separate visual channels are optional,
never broadcast another player's claim, and do not modify timers,
advancement credit, private inventory or ordinary behavior.

### Suppress private hints for a malformed saved slot

On a stopped disposable copy, use the
[unknown-slot control](QA-PRIVATE-OVERFLOW.md#refuse-an-unrecognized-slot-without-changing-the-save)
to give just one owner a slot outside the private menu. Keep the refresh
deadline in the future, leave decay off, and rejoin with both owners.
The affected owner must receive neither a refresh cue nor an unopened cue.
The other owner's structurally valid claim must still qualify for their
own refresh cue. Restart and repeat before either player opens the holder.
Compare the exact saved slot data and deadline, player inventories, loose
items and the ordinary shared barrel. Sampling alone must not change them.

For an integration control, repeat the occupied-barrel check with unopened
hints enabled. The guest should see their unopened cue while only the host
is viewing the barrel. Both clients still see the same open barrel front.
After the guest takes their own emerald, the cue stops for that guest.
Keep the ordinary barrel stocked and repeat the visibility and item-count
checks after a full restart.
