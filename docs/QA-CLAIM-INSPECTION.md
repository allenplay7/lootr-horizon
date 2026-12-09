# Disposable-world check for operator claim inspection

Use a new isolated Horizon 26.3 instance with the exact build pinned in
[`horizon-mod.toml`](../horizon-mod.toml) and two players with different persistent UUIDs.
Keep timers disabled and use the [one-emerald fixture pack](../tests/fixtures/custom-loot-pack).
Have the host act as operator and explicitly leave the guest unopped.

1. With **v0.4.3** installed, place a vanilla chest with
   `{LootTable:"lootr_qa:chests/sample",LootTableSeed:-1234567890123L}`. The host opens it and takes
   their one emerald. Save and shut down. Install the candidate into the same throwaway
   instance without regenerating the world. Rejoin with the same host UUID.
2. The host runs `/lootr inspect-claim <pos> <host-uuid>`. It reports a saved claim even
   though that claim is empty. Inspect the guest's UUID before their first open. It reports
   no saved claim. A garbage UUID is refused. No menu opens and none of these commands
   changes the count shown by `/lootr status <pos>`.
3. A guest with level 0 tries `inspect-claim`, `reset-uuid` and `reset-player` targeting
   the host, plus `reset-all` at the same chest. Horizon must reject all four without claim
   feedback or mutation. If a level-1 player is available, repeat the checks at that level.
   Opening the chest as the host still shows the depleted claim. Opening it as the guest
   shows one personal emerald. Leave that emerald in the guest's menu and have the guest
   disconnect.
4. From the host, inspect the guest's UUID in canonical and compact form. Both report a saved
   claim without opening a menu. Inspect a UUID that has never joined, and confirm the result
   remains absent. Confirm the block's saved seed and the count of two claims remain unchanged.
   An ordinary vanilla chest next to the fixture must be rejected by `inspect-claim` and keep
   its shared items.
5. Save, stop, and restart. Rejoin both identities. The guest can take exactly one emerald
   and the host's claim stays empty. Reopening either claim does not produce another emerald.
   Both inventories still have one emerald and both inspection results still say a claim exists.
6. As an operator, run `reset-uuid` on the guest **after** the no-duplication check.
   Confirm inspection now reports the guest absent and the host saved. This checks that
   administrative inspection did not change the existing reset semantics.

Capture the candidate commit and package checksum, Horizon build, the operator and guest
command results, and both private menu states after restart. Do not attach real saves or
real player inventories.

### Repeat the isolation checks with `horizon-ctl`

Use two separate Windows test instances, distinct local `--control-socket` JSON
paths, and English command feedback. Name the disposable host world
`lootr-qa-operator-<suffix>`. Start the integrated host at `2.5 100 -1.5` in
Survival, with commands available to the host but not its LAN guest. Start
the guest at the title screen with no signed-in account overriding
`LootrOpGuest`. The driver connects that profile only to the host's loopback LAN
port. Use a separate game directory and never point the driver at an existing save.
Use rendered clients because the pinned `screen` command waits for a drawn frame.
Set `/defaultgamemode survival` before connecting a fresh guest. The pinned server's
LAN status can list the local host under `guests`. The driver ignores that one exact
host row and still rejects other connected players.

On v0.4.3, set up the test site with the fixture data pack enabled:

```mcfunction
/fill -3 99 -3 6 99 3 minecraft:stone
/setblock 0 100 0 minecraft:chest{LootTable:"lootr_qa:chests/sample",LootTableSeed:-1234567890123L}
/setblock 4 100 0 minecraft:chest
/item replace block 4 100 0 container.0 with minecraft:diamond
```

Take the host's single Lootr emerald and close the menu. Neither test
player should have any other emeralds or diamonds. Save, stop, and install
the candidate. Open the same test world and LAN with no guest connected.

```powershell
python tools/check_operator_isolation.py --ctl C:\Horizon\horizon-ctl.exe --host-socket C:\Fixtures\op-host.json --guest-socket C:\Fixtures\op-guest.json --world lootr-qa-operator-01 --report C:\Fixtures\op-first.json
```

The driver checks the two UUIDs, the host's existing depleted claim, the
guest's absent claim, and the original seed. It requires eight fresh denials
by running the four guest commands at permission levels 0 and 1. It changes
only the disposable guest using the pinned host's `lan op` control and restores
level 0 before opening menus, even if a refusal check fails. It then verifies the host
still gets no item and the guest gets exactly one independent emerald.
Both players open the ordinary chest together. When the host takes its one
diamond, the guest's view must become empty too.
Start with no dropped items near the fixture. The driver also checks for
loose items at the end of each phase, since one extra drop would not
necessarily change either player's inventory.

Disconnect the guest to the title screen and fully restart the host
process. Reopen the same world, use the same profiles, and open LAN with
no guest connected. Run the same command with a different `--report` and
`--after-restart C:\Fixtures\op-first.json`. Use a fresh first-phase report
that includes the two permission levels and, on Windows, the host process
receipt. Both personal claims must still
be depleted, each player must still own one emerald, and the ordinary
chest must be empty with its one diamond held by the host.

On Windows, the driver checks that the process owning the Horizon
loopback endpoint started after the initial report. A same-process world
reload is not a pass. The driver does not stop or start Horizon. On other
platforms record the restart separately. Record the installed package
checksum separately on all platforms. The driver does not automate the operator's
intentional reset at the end of the manual case, or the prepare/area fixtures
below. Its CI tests use modeled replies, not game clients.

## Explicit conversion without opening a claim

Use a separate copy of the disposable world. Give the guest no elevated
permissions. Create eligible unopened chests using the one-emerald pack:

```mcfunction
/setblock <pos> minecraft:chest[facing=east,waterlogged=true]{LootTable:"lootr_qa:chests/sample",LootTableSeed:-1234567890123L}
/lootr prepare <pos>
/lootr status <pos>
```

1. Have the level-0 guest try `prepare` before the operator does. The target
   must stay vanilla, with its original pending table and seed. Repeat at
   level 1 if possible. After the operator runs it, verify the block is Lootr,
   with the same facing, waterlogging, table and seed, zero claims and no
   timer deadlines. Neither player opens a menu or receives an item from the
   command. Repeating the command must refuse the converted block.
2. Add negative controls using a normal chest with a manually inserted
   diamond, a locked table chest, a styled-name chest, a paired chest, and a
   pending chest whose table is blacklisted. Confirm each refusal preserves
   the block and data. Open the normal chest as both players and confirm
   it remains shared vanilla storage. Do not open unopened table controls
   during the byte or NBT comparison.
3. Save and restart before either owner opens the prepared chest. Verify
   both owners are still unclaimed. Have each take exactly one emerald
   from their own menu, reopen both depleted claims, and restart again.
   Neither owner receives a duplicate. Confirm the denied controls still
   have their original data.
4. Verify an unloaded position is refused with no changed or generated
   chunks and check a prepared vanilla barrel, trapped chest and
   uncoloured shulker box on the pinned build as additional type controls.

### Prepare literal names without consuming loot

In a disposable LAN world with the one-emerald loot pack, set up an unopened
east-facing single chest named `Survey cache — Δ` and an unopened barrel
named `Barrel map`, each with a different signed seed. Use
`CustomName:"Survey cache — Δ"` and `CustomName:"Barrel map"` respectively.
Add an unopened chest with `CustomName:{text:"Styled control",color:"aqua"}`
and an ordinary chest with one diamond as controls.

As a level-0 or level-1 guest, try both preparation commands and confirm
nothing changed. As the operator, prepare the literal chest with
`/lootr prepare`. Preview an area containing the barrel and the two controls.
Only the pending literal barrel should be a candidate. Prepare the area
and check that both converted blocks have their exact facing, seed and
`lootr_title` with zero claims and no timers. The styled chest must retain
its exact title and pending table. The ordinary diamond stays shared.
Neither preparation opens a menu or awards items.

Restart the host before opening. Let both players open the named private
chest and barrel and confirm the exact titles. Let only the guest take the
one emerald from each. A second restart must leave the host’s stock and the
guest’s empty claims unchanged. Open the styled chest normally and verify
it still offers one shared vanilla emerald, never a private claim.

Repeat the preview and preparation checks with the
[lossless Unicode controls](QA-CUSTOM-LOOT.md#refuse-a-title-that-cannot-be-copied-losslessly).
An invalid UTF-16 title must not enter the area candidate list, and a
direct `/lootr prepare` must leave its pending table and seed alone.
The valid non-BMP control must keep its exact name after preparation,
private opening and restart.

## Preview an area without changing the save

In a new disposable instance with the candidate, place five blocks in one
loaded row with no adjacent chest halves. Use the fixture's one-emerald
table for the allowed control and preserve the same signed seed for both
pending inventories. This test is
independent from the preceding save-upgrade and multiplayer cases.

| Position | Saved test state | Expected category |
| --- | --- | --- |
| `0 100 0` | Single vanilla chest with a pending allowed table | Ready |
| `1 100 0` | Single vanilla trapped chest with a pending allowed table excluded by its explicit table blacklist | Ineligible |
| `2 100 0` | Ordinary vanilla barrel containing one diamond | Ineligible |
| `3 100 0` | Converted Lootr barrel with an existing depleted claim | Already Lootr |
| `4 100 0` | Stone | Other |

Use two different table IDs for the first two controls so that only the
second is blacklisted. Issue `/lootr inspect-area 4 100 0 0 100 0` as the
operator. It should count one ready, two ineligible, one already Lootr,
one other, and none unavailable. It should list only `0 100 0`.

Replay the command as a level-0 guest and then at level 1 if available.
Neither should get a preview. Check an area fully outside the loaded chunks
and a box over 4,096 positions. The first should report only unavailable
positions without generating chunks. The second should refuse the range.
Run the original preview twice and compare the pending tables and seeds,
the barrel's diamond, and the depleted claim. None should change and no
menu should open. After restarting, repeat the preview in the same chunk.
Finally, run `prepare` only on `0 100 0`. A fresh preview should now report
zero ready and two already Lootr. The other controls must remain unchanged.

Keep the operator and guest command results with the install and restart
evidence. The preview never performs bulk conversion.

## Prepare a small loaded area

`/lootr prepare-area <from> <to>` is a level-2 operator command for existing
unopened loot tables only. It is separate from the read-only `inspect-area`.
Both commands normalize the corners and inspect at most 4,096 block positions
in the command's dimension. The write refuses the entire request if any
position is unavailable or if there are more than 32 eligible blocks. It joins
no chunks and skips ordinary, filtered, or already converted storage.

1. In a disposable instance, put one pending chest, trapped chest, barrel and
   uncoloured shulker in the same loaded area. Give them a signed seed and put
   an ordinary non-loot-table barrel and a blacklisted pending chest between
   them. `inspect-area` should list only the four eligible coordinates. Before
   applying, verify that a level-0 and level-1 guest cannot run `prepare-area`.
2. Run `prepare-area` with the corners reversed. Expect four prepared blocks,
   with their original facing, signed seed, table and chest waterlogging. Check
   zero claims and no deadlines. No menus, inventory items, or drops are created.
   The two ineligible blocks must retain their data. Repeating the command
   prepares zero and must not reset any claim.
3. Before the first apply, include an unloaded coordinate along with a loaded,
   otherwise eligible block. The request must refuse before any write. Also
   try more than 32 eligible barrels in a loaded row and a 4,097-position box.
   Both requests must leave the blocks vanilla.
4. Save and restart before opening the prepared containers. Check the settings
   and all four zero-claim states. Open each as two distinct LAN players.
   They receive independent one-item claims and the ordinary barrel still
   has its single shared item. After taking loot, restart and verify the exact
   counts, depleted claims, and shared vanilla storage without new items.

This is not an atomic area rewrite. After the complete read-only preflight,
the command rechecks and prepares each candidate using the single-block
policy. If a write fails, it reports the failing coordinate and how many had
already succeeded, and makes no attempt on later candidates. Run `inspect-area`
again to see the current state.

## Upstream command scope

- Java Lootr's `open_as` and `open_as_uuid` open the stored inventory under a different
  player's identity. Horizon's inspection intentionally returns only the presence of a
  saved claim, without making another identity's slots available for clicks.
- Java Lootr's `custom-chest` and area convert commands use placed items as a reference
  inventory. That is separate from converting a pending loot table and requires a defined
  reference-inventory format and explicit safe conversion semantics in this port. The
  `prepare` and `prepare-area` commands do not use reference inventories. `inspect-area`
  is a read-only aid for selecting eligible targets, not Java's area conversion.
  The pinned host transaction covers block-entity data and item storage, not
  the block-state replacements an atomic area conversion would need. A safe
  all-or-nothing apply would need that coverage or a host-owned batch operation.
- Java Lootr's `custom-map` name refers to converting generated chunks across a dimension,
  not filling a held map. Its job enumerates generated chunks from region files, including
  unloaded chunks. Horizon's SDK can enumerate **loaded** chunks but does not provide an
  equivalent generated-region index with a safe bounded conversion job.
- Java Lootr's `force_chunk`, `force_radius`, and `force_all` enqueue block entities for
  Java Lootr's conversion ticker. The Horizon port has no equivalent queue. It converts on
  eligible manual open and services deadlines through registered block-entity ticks. A
  repair command needs a specific recoverable state and must preserve saved claims first.

## Verify preparation never rolls the old vanilla table

This check covers the interaction between the operator commands and the [conversion fix in PR #35](https://github.com/allenplay7/lootr-horizon/pull/35). A zero-claim status alone is insufficient. On the pinned host the original storage could roll once during replacement and be discarded without creating a claim.

Use the separate [structure-policy fixture and probe from PR #34](https://github.com/allenplay7/lootr-horizon/pull/34), including the update that logs an arming marker even after restart. Use seed 42 on fresh normal terrain in a disposable Windows instance on the pinned host. Capture the output from each of the three host processes to a separate UTF-8 log. Start each with `--game-tests`, the probe installed and the same throwaway save after the initial phase. These are expected controls for this data pack, not changes to normal structure generation.

1. Load chunk `0 0`. Place a downward-facing hopper at `9 26 9` without opening the generated chest at `9 27 9`. It should take one emerald. Confirm the chest remains vanilla, is now empty, and has no pending table. This is the one expected fill event and proves the observer can detect a real roll.
2. Place safe platforms and four separate pending containers in the column at `x=9, z=9`. Put a chest at Y=150, trapped chest at Y=95, barrel at Y=85 and shulker box at Y=75. Give all four `{LootTable:"minecraft:chests/buried_treasure",LootTableSeed:-1234567890123L}`. Put an ordinary stocked barrel with one diamond at `10 85 9` and a vanilla pending chest at `10 95 9` with that same table and seed and the rich name `CustomName:{text:"Styled control",color:"aqua"}`.
3. Verify a level-0 guest cannot prepare a target. As operator, preview `/lootr inspect-area 9 75 9 10 95 9`, then explicitly try and refuse the styled-name chest with `/lootr prepare 10 95 9`. Verify both ordinary controls and each pending target stay unchanged. Use `/lootr prepare 9 150 9` and `/lootr prepare-area 9 75 9 10 95 9`. Verify all four conversions retained facing, table and signed seed, each reports zero claims and no timers, and there is no vanilla pending tag or shared inventory on any converted block.
4. Save and restart the whole host process. Reconnect the same two identities. Verify the prepared state still has no claims and repeat the ordinary controls. Now both players open every converted container. Let only the guest take one emerald from each. Check that the host retained one private emerald per container and that the guest's inventory contains exactly four.
5. Save and restart the host again. Confirm all four guest claims stay empty on open, each host claim still has its original slot, and all ordinary controls and exact item totals are unchanged. There should be no loose items. After stopping the host, run `python tools/check_operator_roll_log.py first-host.log prepared-restart.log claimed-restart.log`. The checker expects one genuine vanilla fill in the first process and none in the prepared targets in any process. It refuses a quiet log unless the observer was armed in that process.

## List current claims without reading private items

Use a fresh disposable LAN world and two distinct player identities. Use the custom-loot fixture above or a disposable copy made on v0.4.3 with a stocked owner's claim and a spent guest claim. Do not use a real save.

1. Both players open the same converted block. Leave the host's claim stocked and exhaust the guest's claim. Close their menus. With the guest still online, the host runs `/lootr openers <pos>` and gets two compact UUIDs in ascending order. The guest must not receive the list or item information. Both forms of the command must be refused when that guest invokes them at permission level 0.
2. Add eight or more synthetic offline claim compounds with distinct keys `lootr_player_<32 lowercase hexadecimal digits>` using the operator's `/data merge block` **in the disposable fixture only**. Include empty compounds. Inspect the first eight and follow the offered cursor. Across pages, each saved claim UUID must appear exactly once, with no player names or item data. An invalid cursor must report an error without listing any identities.
3. Record both actual claims, the signed seed and the inventory of an ordinary stocked barrel. Repeat the inspection after saving, fully stopping the host and rejoining. The same UUIDs, exact claim payloads, and ordinary inventory must survive. The spent guest must not receive another item.
4. Reset one synthetic UUID with `reset-uuid` and confirm it disappears from the listing, with no change to either real fixture player. A pending vanilla chest must not convert or roll when targeted by `openers`.

This is a list of currently saved claims, including unopened rolls saved when a menu could not be opened. It does not expose the Java implementation's historical opener set or use a profile cache. Results reflect the save when each page is requested. Concurrent resets or refreshes can change later pages.

## Reset one owner inside a bounded loaded area

Java Lootr has a world-wide `clear` command. Horizon's port stores claims in
individual block entities, so the following commands never scan offline
regions or reset everyone in a container:

```text
/lootr preview-reset-area <from> <to> <uuid>
/lootr reset-area-uuid <from> <to> <uuid>
```

Both require permission level 2 and a full UUID, in canonical or compact
form. The corners are inclusive and can be given in either order. The area
must be loaded in the command's dimension and must contain at most 4,096
positions and at most 32 matching saved claims. A malformed UUID, unreadable
target, unrecognized private slot layout, unsupported stack record, ambiguous
saved owner key, or excess size refuses the batch without changing any claims.
This also applies when the saved item is missing from the running registry or
the pinned host rejects its components. Both preview and apply validate the
selected owner's saved stacks with the same decoder used by the private menu.
Refusal reports the failing coordinate without revealing item or owner data.
The preview reports counts, not identifiers or items. The apply command
rescans and commits the selected NBT resets before closing that owner's
affected window. It never clears another owner's claim or resets timers.
A removed claim can intentionally roll again on that owner's next open.

Test with two loaded Lootr containers, a third Lootr container just outside
the box, and an ordinary stocked chest inside it. Have the guest take their
own one-item loot from all three, then keep their window open on one of the
two inside. Keep the host's untouched private claims in all three. Verify a
guest cannot preview or apply, even when requesting their own UUID, and that
the operator's preview leaves both menus and all saved claims unchanged.
Apply as operator and verify the guest's inside window closes, the host's
window and claims stay intact, and only the guest's two inside claims are
absent. The outside claim stays spent and the ordinary chest stays shared.
Save and restart before any reclaim. Confirm exactly one fresh claim when
explicitly reopening a reset target, with no repeat refill, other claim
changes or loose items.

Repeat with a new disposable copy and use the
[unrecognized-slot setup](QA-PRIVATE-OVERFLOW.md#refuse-an-unrecognized-slot-without-changing-the-save)
to add slot 27 to the selected player's claim in the second container.
Both preview and apply must refuse the entire batch. Confirm the first
claim, the malformed second claim, and the other player's claims and window
are unchanged. Save and restart before checking their saved data again.
After removing just the synthetic slot, repeat the valid reset and check
the same inventory, shared chest and no-drop controls.
Run the same refusal once more with slot 27 absent and the explicit count
removed from an otherwise valid slot in the second target.

On a separate disposable copy, keep the first selected claim readable and
temporarily give the later selected claim a single slot with a positive
count but an item ID missing from the registry. Use a deliberately unregistered
ID such as `lootr_qa:absent_item`. Repeat with a registered item and a
component patch the pinned decoder rejects (for example `components:{"minecraft:damage":-1}`).
The other owner's saved claim, a pending vanilla chest, and ordinary shared
storage are controls. Require both area commands to refuse at the later
coordinate without revealing the item ID or component. Compare both sets of
saved NBT and live menus before and after the refusal and after a full host
restart. Restore just the original slot, verify the preview and apply now
work, then verify exactly one intentional refill and no loose items. The
explicit single-target reset commands retain their existing behavior.

On a separate disposable copy, leave the first selected claim valid and use
the [owner spelling fixture](QA-PRIVATE-OVERFLOW.md#refuse-two-spellings-of-the-same-saved-owner)
on the later target. First test with only the mixed-case key, then with
both mixed-case and canonical keys. For both shapes, invoke preview and apply
as operator. Each must report the later coordinates and make no change, not
skip the ambiguous claim and reset the earlier target. Verify the two saved
holders and the other player's live menu and ordinary shared chest are
unchanged. After a full host restart, repeat the refusal with the duplicate
keys still present. Restore only the canonical spelling and verify the
normal two-target reset, one intentional refill per reset target, and no
loose or duplicated items.

## Distinguish open history from current claims

This check requires the first-open accounting draft and two distinct LAN
players. Use a disposable instance on the pinned host with timers disabled,
a converted chest with a one-emerald table and a nearby ordinary barrel
containing one shared diamond. Never edit a normal save. Use a stopped copy
of a v0.4.3 fixture for the upgrade case.

1. Both players open the new private chest once. Leave the operator's
   emerald in place and have the guest withdraw exactly one. Only the
   level-2 operator should receive the output of
   `/lootr opener-history <pos>`. It should list both UUIDs, including the
   depleted guest, without names or item information. The guest must
   receive neither the operator's output nor their own listing when
   invoking either command form at level 0 or 1.
2. In another disposable checkout, use `/data merge block` on a copied
   holder to add more than eight synthetic
   `lootr_opened_<32 lowercase hex digits>` keys with value `1b`.
   Add one pending value `0b`, a wrong-type value `1`, a mixed-case key
   and a legacy `lootr_player_` compound with no matching history key.
   Across the history pages, every canonical `1b` UUID should appear once
   in ascending order and none of the four controls should appear.
   `openers` still lists current claim compounds rather than history.
   A malformed cursor should list neither. Compare raw NBT and item
   counts before and after inspection to confirm it writes nothing.
3. On the unmodified first fixture, run `reset-uuid` for the depleted
   guest. Before any further private opening, restart the whole host and
   compare both lists. The guest's current claim is absent and their
   history record remains. The operator's private slot and the ordinary
   barrel still contain their one item each. No extra items should appear.
   Then let the guest open and withdraw their one intentionally reset
   reward. Reopening cannot refill it or increase the historical count.
4. On the v0.4.3 copy, a pre-existing claim without a history key appears
   only in `openers` until that claim is accounted for by an ordinary
   open. Reopen the spent guest's claim without resetting it. It stays
   empty, records the guest without new first-open advancement credit,
   and remains that way after another full restart.

A listed UUID means only that the saved marker is accounted for. The port
does not infer previously erased history or look up player names.

## Diagnose one unreadable private claim without opening it

Run this on a disposable copy of the two-player fixture, with timers
disabled. Leave one player's private stack stocked, withdraw the other
player's one stack, and keep a nearby ordinary barrel stocked with one
shared diamond. Use the same UUIDs after a full host restart.

1. Both usable claims should give the same positive `inspect-claim` result,
   even though only one contains items. A third, unused UUID should give
   the same no-claim result as before. Guests at permission levels 0 and
   1 must not be able to get any of these results.
2. In separate copies, use the
   [saved-data guards fixture](QA-PRIVATE-OVERFLOW.md#refuse-an-unrecognized-slot-without-changing-the-save)
   to test a non-inventory owner record, an unsupported slot key, a missing
   stack count, and a mixed-case owner alias. The operator should receive
   only the matching category. Do not include any item IDs or counts,
   offending keys, or component data in the result. The other owner's
   result and usable inventory must stay unchanged.
3. Store a syntactically valid item ID from an absent test namespace in
   an otherwise valid private stack. The operator should see a
   missing-registry category, not the item's ID or a no-claim result.
   In another copy, use a registered item with invalid negative damage
   in its component patch to get a separate decoder refusal. Compare
   the exact saved claims, seed and current menus before and after
   each inspection. No claim should open, mutate, or roll.
4. Restart each test copy and repeat the inspections before repairing
   only the synthetic damage. The repaired stocked claim should give
   its original stack one time. The already-depleted claim must stay
   empty and the ordinary barrel must still have its shared diamond.
   Check exact player totals and no loose items.

This is a diagnosis, not a repair command or a way to access another
player's inventory. It applies the same saved layout and item decoder
checks as a private menu without creating one.

## Refuse an ambiguous owner in a targeted reset

Use a disposable copy of the same two-player fixture, with automatic
timers disabled. Leave the host's claim stocked and the guest's
claim depleted. Keep an ordinary barrel with one shared diamond. Save
and stop the host before changing any saved claim.

1. Use the [owner spelling control](QA-PRIVATE-OVERFLOW.md#refuse-two-spellings-of-the-same-saved-owner)
   to create two independent copies. Put only the noncanonical spelling
   of the host's UUID key in the first copy. In the second put both
   spellings, with different contents so a deletion cannot be missed.
   Use test profiles with a hex letter in the target UUID and record
   exact NBT for each copy. Leave the guest's saved claim unchanged.
2. Start each copy. With the guest viewing their depleted claim, an
   operator tries `reset-player` targeting the host and `reset-uuid`
   with the same host UUID. Both must report an ambiguous owner key and
   make no change. No window should close. Compare the entire saved
   compound and the two player inventories. Repeat `reset-uuid` as
   operator with the host identity offline, and verify that no private
   record or item detail appears in the response.
3. Restart fully, rejoin and repeat the refusals. No canonical claim is
   recreated or removed, and no stacks spill. Verify ordinary shared
   storage is unaffected. In a separate repaired copy restore only the
   original canonical host claim, then retry the targeted reset.
   The host can take exactly one new emerald after the intentional reset.
   A repeat open yields nothing, the guest's claim is still depleted,
   and the signed seed and ordinary diamond are unchanged.

## Refuse a targeted reset of an unreadable claim

1. In a new disposable world install the matching Lootr candidate and its
   single-emerald QA loot data pack. Prepare an east-facing barrel with
   `LootTable:"lootr_qa:chests/sample"` and `LootTableSeed:-771L`. Keep a plain
   vanilla chest with one diamond nearby. Keep automatic timers disabled and,
   after both players open the barrel, set the converted holder's
   `lootr_refresh_at` and `lootr_decay_at` to distinct future Long deadlines.
2. A leaves their emerald in the menu. B takes their original emerald,
   leaving an empty saved claim and an open menu. From the console add a
   synthetic String under slot key `"27"` in B's claim. Use only the
   disposable save. With both menus still open, target B using both
   `reset-player` and `reset-uuid`. Both must refuse with a generic message,
   without revealing the raw tag or either owner's key. Neither menu closes,
   both saved claims and both deadlines are unchanged, and retrying B's
   menu inputs pays nothing.
3. Save, stop the host process, and restart the same world. Reconnect both
   original player identities. Verify the refusal still holds and A's stored
   emerald is untouched. Delete only the artificial slot. A takes their
   original emerald and B retries the depleted menu and receives nothing.
   Now a deliberate `reset-player` for B succeeds, closes only B's menu,
   and permits exactly one new roll for B.
4. Save and restart again. Confirm both claims stayed empty and repeat pickup
   inputs pay nothing. The original signed seed, deadlines, and the ordinary
   chest's one diamond remain unchanged. Confirm there are no loose items.
