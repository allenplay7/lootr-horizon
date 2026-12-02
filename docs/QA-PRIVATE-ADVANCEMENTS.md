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

## Scope

The bundled advancements use vanilla artwork and toasts, no chat announcement, and no
item, XP, recipe, or function rewards. Reopening an existing claim can earn newly
installed advancement progress. The host saves and deduplicates completion using its
normal player advancement data. Logout, reset, and refresh do not clear advancement
progress. The trigger does not send a claim inventory or a player's UUID.

Java Lootr also ships opening-count milestones and container, archaeology, social, and
other special advancements. Their triggers and some underlying gameplay are still
unported. Java's `custom-map` is a dimension conversion job tracked in
[#17](https://github.com/allenplay7/lootr-horizon/issues/17), not a filled-map item.
Claim-specific skins, particles, and refresh/decay notifications are outside this first
set. Shared block textures are unchanged.
