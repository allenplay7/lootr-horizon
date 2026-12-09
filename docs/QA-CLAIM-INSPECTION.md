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
