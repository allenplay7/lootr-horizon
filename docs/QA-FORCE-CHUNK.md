# Disposable check for the loaded-chunk recheck

This is a bounded equivalent of Java Lootr's single-chunk repair command for
pending vanilla loot tables. It does not implement Java's unbounded radius
and all-chunk commands, custom reference inventories or the saved-world
conversion job. [Pinned upstream command](https://github.com/LootrMinecraft/Lootr/blob/fef3d548482ce08ba43fa9acaeaac71bc842e9ed/common/src/main/java/noobanidus/mods/lootr/common/command/CommandLootr.java#L553-L616)

Use a new disposable world on Horizon 26.3 `11cd4438` and two distinct players.
Install the same checked package on the host and clients, and enable the
[deterministic loot table](../tests/fixtures/custom-loot-pack). In the server
configuration, set `convert_on_chunk_load = false` and blacklist
`minecraft:chests/simple_dungeon`. Leave refresh and decay disabled.

- In one chunk, place two unopened vanilla containers with the fixture table
  and different signed seeds, a container using the blacklisted table, and
  a normal barrel stocked with one diamond. Place another eligible pending
  container just across the chunk boundary. A named vanilla container or a
  pending table with stored items should also remain vanilla.
- A non-operator must not be able to queue the chunk from player chat. A
  command block or function must be refused even with sufficient permission.
  From the server console run `lootr force-chunk <pos>`, using any block
  position within the target chunk. Neither the confirmation nor the queue
  discloses owner data. No existing claims should change.
- After the next level tick, only the eligible pending containers in that
  chunk should be converted. Check the saved seeds and that no owner
  claim exists until the first open. The blacklisted, named, ordinary
  and adjacent controls must remain vanilla. An unloaded chunk request
  must refuse without loading it.
- Have one player take one emerald, then have the other open the same
  holder and leave their own emerald. Queue the chunk again and restart
  the host. Reopen and try to withdraw again. The first player remains
  at one emerald and the second claim remains stocked. The ordinary barrel
  keeps its one diamond and no loose items appear.
- Repeat on a separate disposable save created with v0.4.4. An existing
  private holder must keep both exact claims. A saved pending vanilla
  container in the target chunk must still be convertible without opening it.

With `disable_conversion = true`, the command refuses without enqueuing.
A request is not a saved job. Pending operator work is capped at 16 chunks,
is deduplicated with normal streaming work, and is discarded on unload
rather than forcing a chunk to remain resident.
