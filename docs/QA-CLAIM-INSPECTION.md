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
   diamond, a locked table chest, a named chest, a paired chest, and a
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

## Upstream command scope

- Java Lootr's `open_as` and `open_as_uuid` open the stored inventory under a different
  player's identity. Horizon's inspection intentionally returns only the presence of a
  saved claim, without making another identity's slots available for clicks.
- Java Lootr's `custom-chest` and area convert commands use placed items as a reference
  inventory. That is separate from converting a pending loot table and requires a defined
  reference-inventory format and explicit safe conversion semantics in this port. The
  single loaded target accepted by `prepare` is not a reference-inventory or area job.
- Java Lootr's `custom-map` name refers to converting generated chunks across a dimension,
  not filling a held map. Its job enumerates generated chunks from region files, including
  unloaded chunks. Horizon's SDK can enumerate **loaded** chunks but does not provide an
  equivalent generated-region index with a safe bounded conversion job.
- Java Lootr's `force_chunk`, `force_radius`, and `force_all` enqueue block entities for
  Java Lootr's conversion ticker. The Horizon port has no equivalent queue. It converts on
  eligible manual open and services deadlines through registered block-entity ticks. A
  repair command needs a specific recoverable state and must preserve saved claims first.
