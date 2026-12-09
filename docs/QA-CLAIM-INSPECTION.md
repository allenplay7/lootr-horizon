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
