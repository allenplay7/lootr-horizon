# Read-only operator claim checks

Use a new disposable world on the pinned Horizon 26.3 host and two distinct
player identities. Install the matching package and the [custom table fixture](QA-CUSTOM-LOOT.md).

1. Have both players open one converted holder. Let only one withdraw the
   emerald. As the server console, inspect that player's UUID in compact and
   hyphenated form. The empty saved claim still exists. Inspect a missing
   UUID and confirm no claim appears.
2. Using only the disposable world, add synthetic offline owner compounds so
   there are more than eight saved markers. Check the sorted first page, the
   exclusive cursor on the next page, and the empty result after the last
   owner. A malformed top-level marker is not listed. Inspection reports that
   marker as unreadable and reports conflicting owner spellings as ambiguous.
   The commands never display inventory contents, even for malformed slots.
3. Give the first player operator level 2. Verify they get inspect and list
   feedback in chat, while the other client receives no claim output. Repeat
   with the other client at levels 0 and 1 to check denial. Even an operator
   who did not invoke the command should not receive its results. Functions
   and command blocks do not receive owner data.
4. Run the commands against an ordinary stocked barrel and an unopened vanilla
   loot-table chest. Neither should be changed or converted. Save and restart
   the host. Check that the two private inventories, original seed and ordinary
   contents are unchanged. The spent player must not receive a second item.

## Upstream `open_as` and the synthetic view probe

Java `open_as` resolves a cached profile and `open_as_uuid` accepts a UUID.
Both look for an existing saved inventory at the command position or below it
and pass that live inventory to the command player's menu. Neither entry point
uses a separate read-only copy. Horizon's `inspect-claim` still reports
markers only. The separate, opt-in `view-claim` below shows a snapshot and
never uses a live inventory as backing storage.
[Pinned Java commands](https://github.com/LootrMinecraft/Lootr/blob/fef3d548482ce08ba43fa9acaeaac71bc842e9ed/common/src/main/java/noobanidus/mods/lootr/common/command/CommandLootr.java#L309)

The standalone [storage probe](QA-AUTOMATION-PROBE.md) lets an operator test
an **unbacked** one-row menu with one synthetic diamond. It reads no claims,
has no target identity or position, and cannot give the diamond to anyone.
Unlike Lootr's claim menu, its click hook resends a fixed snapshot without an
item transfer. It checks the player's actual operator level independently of
command execution permission and matches events to the viewer and window.
[Pinned host menu API](https://gitlab.com/horizon-rust/horizon/-/blob/11cd4438f756aa5ed1fb90802dfde0cf7a9e38be/crates/horizon-mod-vocab/src/host/menus.rs)

1. Install the separate probe and the matching Lootr package in a disposable
   world. Give player A operator level 2. With game tests disabled,
   `/lootr-view-only-probe open` must refuse. Prepare the private and ordinary
   controls as above, with A's emerald spent and B's still in their claim.
2. Restart with `--game-tests`. The console must be refused even with
   `execute as <operator> run lootr-view-only-probe open`, and regular player B
   must not be able to invoke the command. Have B open their normal claim.
   As A, run `/execute as <B> run lootr-view-only-probe open`. Only A should
   get the one-diamond fixture menu. B should still see their own emerald.
3. Try left click, right click and shift-click on the diamond. It must stay
   in the displayed slot, never in the cursor or player inventory.
   With the menu still open, use A's headless control socket to send
   `command lootr-view-only-probe report`. The reply in chat must include
   `resynced modes=03` once pickup and quick-move have both been processed.
   B should neither receive that feedback nor have their claim changed.
4. Deop A while A's view is open. On the next click the probe should close
   only A's view. Save and restart. Neither player should have gained a
   diamond, the ordinary control should still have its one diamond, and
   only B should be able to claim their remaining emerald, exactly once.

This tests the host transport, permission and no-transfer behavior for the
listed clicks without reading real claims.

## Test the opt-in saved claim view

Use only a disposable world and two distinct UUIDs. No storage probe is
needed. Put a pending one-emerald loot table in a converted trapped chest
and put one diamond in a normal vanilla barrel as a control. Have both
players claim the trapped chest. A takes their emerald, B leaves theirs.

1. With the default configuration, an in-game operator A cannot run
   `/lootr view-claim <pos> <B-uuid>`. Stop and restart the server with
   `allow_claim_views = true`. The console, command blocks, functions, and
   regular player B must still be refused. A must be in reach. A far-away
   position, a vanilla barrel, an unopened UUID, a malformed saved claim
   and a duplicate case alias must not open a view or generate loot.
2. Use A's command while B has their ordinary private menu open. Only A
   should receive the read-only view. The trapped-chest signal must still
   count B as the only ordinary opener. Try pickup and shift-click from
   the snapshot and confirm the cursor and inventories do not change.
   Also exercise swap, throw, drag, clone, and pickup-all on a native
   client before approving a gameplay release. A can see their own spent
   record as an empty menu without getting a second item.
3. While A is viewing B's stocked snapshot, let B withdraw normally. A's
   view must close at the next tick, while B's own menu stays open and B
   receives exactly one emerald. Repeat with a fresh disposable claim for
   the source-change checks. A's view must also close after an operator
   removes the viewed claim, removes the holder, revokes A's operator
   level, or reloads the configuration with views disabled.
4. Stop and restart. Check the original signed seed and ordinary diamond,
   both owners' exact saved records, and the absence of loose items. In a
   separate stopped-save upgrade from v0.4.4, repeat the same checks. The
   feature adds no save fields and never upgrades data on view.

### Run the snapshot checks with Linux headless clients

Use the [Linux runner setup](QA-LINUX.md) and add `--claim-view` with a
candidate containing this command. For a native release archive, select
`--native-sdk-dir` and pass both the candidate and the downloaded, verified
v0.4.4 native archive. For Wasm, use the runtime mode with Wasm archives.

The runner checks default opt-out in the fresh case, then tests console and
non-operator refusal, the in-game operator's reach limit, left/right/shift-click,
permission revocation, and invalidation when the inspector leaves reach or
the owner takes the saved stack. The owner's distinct menu stays open during
those invalidations. It uses the normal private barrel for this replay and
checks exact claims, inventories, the signed seed and ordinary storage
across restart. The result records the package type and input checksums.

Without `--claim-gestures`, the headless driver only exercises regular
left, right and shift-clicks. The optional native fixture also verifies
swap, throw, drag, pickup-all, and creative clone using Horizon's real
client menu API, not physical GUI controls. It does not run the graphical
Launcher or replace the trapped-chest redstone fixture above.

## Bounded area reset

In a new disposable world with the same fixture and two identities, use the
console or level-2 operator chat. Do not run this procedure on a real save.

1. Place two converted barrels in a fully loaded area with an ordinary stocked
   chest and a vanilla chest with a styled name and a pending loot table between
   them. The styled name keeps the unopened control ineligible for background
   conversion. Put another converted barrel outside the area. Both players claim all three
   barrels. One player takes the emerald from each and keeps it. The other
   player leaves their emeralds in their private inventories.
2. Keep both players in the first barrel's menu. Set the spent player's saved
   record at the second barrel to an unreadable fixture compound. Run
   `lootr preview-reset-area <from> <to> <spent-uuid>` and
   `lootr reset-area-uuid <from> <to> <spent-uuid>`. Both should refuse and
   leave every claim and both menus untouched. Also check rejection of an
   invalid UUID, a position outside loaded chunks and an area over 4,096
   positions. A regular player and a command block cannot use these commands.
3. Restart with the malformed record still present to check that it is
   preserved. Repair only the fixture record to an empty spent claim. Preview
   with the corners reversed. Expect two matching claims and no changes.
   Apply the same area. Expect both targeted claims to disappear together,
   only the spent player's menu to close and the other player's claims, the
   outside claim and both vanilla chests to remain unchanged.
4. Restart again. The spent player should get exactly one new emerald from
   each reset barrel, none from the outside barrel and no additional emeralds
   from re-opening. Confirm exactly five earned emeralds, no loose item
   entities and no loss of the other player's saved loot.

## Prepare pending vanilla storage

Use a fresh disposable world, the custom single-emerald table and two
independent profiles. Use operator level 2 for the application commands.

1. In a loaded area, place a single east-facing vanilla chest with pending
   `lootr_qa:chests/sample`, signed seed `-555L` and the literal name
   `Survey cache — Δ`. Add a north-facing barrel with a different signed
   seed and the name `Barrel map`. Add a styled-name chest with the same
   pending table, an ordinary chest with one diamond, and a paired chest.
2. Verify a level-0 and level-1 player cannot inspect or prepare an area or
   convert a selected block. From the console, prepare the named single
   chest. Preview with `lootr inspect-area <from> <to>` with the corners
   reversed. Expect only the named barrel to be a candidate. Refuse an
   unloaded position or a selection exceeding 4,096 cells. Apply the valid
   area and verify exactly one conversion. Run it again and expect zero.
3. Both replacements must have their exact titles, facing, pending table
   ID and seeds, with zero claims, no private menus and no items awarded.
   Verify controls retain their saved data. The preparation uses the
   existing detach-before-replacement path to avoid unpacking the old table.
4. Stop and restart before either profile opens a prepared container.
   Fill both owner claims and let only one profile take each emerald. Stop
   and restart again. The other profile's loot stays stocked, the spent
   profile cannot get another emerald and the ordinary diamond stays in
   normal shared storage. Check that neither phase spawned loose items.

## Windows dedicated fixture

Run the same two-player snapshot checks with `tools/check_windows_gameplay.py
--native --claim-view` on Flowberry, with checked candidate and v0.4.4
archives and the pinned prepared resources. See the [Windows fixture
setup](QA-FLOWBERRY-WINDOWS.md). The run verifies that a demoted inspector
cannot reopen the snapshot and that the owner's menu remains independent.
Add `--claim-gestures` to either native driver to compile a test-only
input hook in the disposable installation. The archive is not modified.
The normal game client submits each gesture and the driver checks both
players' saved claims, inventories, the snapshot, cursor and loose items
after every input.
This does not exercise the graphical launcher or authenticated integrated LAN.

## Upstream reference-inventory operations

On the pinned Java revision, `custom-chest` takes the existing stock
from a supported container with **no** loot table and saves that stock
as the template for new personal claims. `custom-area` applies the
operation within a selection, and `custom-map <level>` enqueues it across
a dimension. The latter does not create a filled map item. These are
not equivalents of Horizon's `prepare` or loaded-chunk recheck commands,
which act on **pending loot tables** and leave ordinary stocked containers
alone. [Upstream command entry points](https://github.com/LootrMinecraft/Lootr/blob/fef3d548482ce08ba43fa9acaeaac71bc842e9ed/common/src/main/java/noobanidus/mods/lootr/common/command/CommandLootr.java#L479)
and [reference handoff](https://github.com/LootrMinecraft/Lootr/blob/fef3d548482ce08ba43fa9acaeaac71bc842e9ed/common/src/main/java/noobanidus/mods/lootr/common/command/CommandLootr.java#L736).

The current SDK can journal saved block-entity data, but the general
`LevelRef::set_block` contract only includes a transactional replacement
for opted-in water cauldrons. A stocked chest-to-Lootr handoff is not
covered by that guarantee. A safe implementation needs an atomic
snapshot-and-replace operation for stocked holders, or a verified equivalent
that restores the exact original holder and stock on a failed write and
cannot publish or spill anything during an abort. It also needs a saved
owner-private template that is independent of spent claims. Do not widen
the existing preparation command to stocked containers while those
guarantees are missing. [Pinned block write API](https://gitlab.com/horizon-rust/horizon/-/blob/11cd4438f756aa5ed1fb90802dfde0cf7a9e38be/crates/horizon-mod-vocab/src/host/levels.rs#L1016)
and [Java saved-reference refusal fixture](JAVA-SAVE-PREFLIGHT.md#verify-refusal-of-a-real-java-reference-inventory).

### Check stocked-holder abort behavior

Run this **only in a disposable world**. The fixture deliberately attempts
to remove its one test item and replace its test chest. When the block
write is not journaled, the fixture chest and item are not recovered. Do
not install this standalone probe in a real world. The command is gated
by `--game-tests`, operator level 2, the exact fixture name and stock,
and the absence of a viewer.

1. Build and install the separate [storage probe](QA-AUTOMATION-PROBE.md)
   with the matching Lootr package. In a loaded position, put a single
   vanilla chest with one plain diamond in slot 0 and no loot table,
   lock, neighbor half, or other data. Use these commands with your
   disposable fixture coordinates:

   ```text
   /setblock 14 100 0 minecraft:chest[facing=north,type=single,waterlogged=false]
   /item replace block 14 100 0 container.0 with minecraft:diamond
   /data merge block 14 100 0 {CustomName:"Lootr Stocked Swap Abort Fixture"}
   ```

2. With game tests disabled, `/lootr-stocked-swap-abort 14 100 0` must
   refuse without mutating the chest. Restart with `--game-tests`. An
   unprivileged player, an identically stocked chest without the marker,
   and a fixture with an open viewer must still be refused. Keep the
   ordinary comparison chest unchanged throughout.
3. Close the fixture menu and run the command from the console. It first
   aborts a data-only clear and requires exact restoration. It then clears
   the same test payload, swaps the empty chest block to stone, observes
   the replacement inside the transaction, and aborts. Require a concrete
   receipt. `replacement survived abort and the stocked holder is absent`
   means general placement was not rolled back. A restored receipt
   requires both the exact old block state and payload. A refusal, an
   unobserved swap, or a partial restore is not proof of support.
4. Check the actual block and holder, and look for loose items. Restart
   and check again. Verify that a separate ordinary stocked chest and
   separate private claims for two players are unchanged. Take the
   remaining private loot as its owner and reopen both claims to check
   for repeat payouts. The probe never transfers the test diamond into a
   player or records inventory contents.
