# Disposable check for the loaded-chunk recheck

These commands are bounded equivalents of Java Lootr's chunk and radius
repair commands for pending vanilla loot tables. They do not implement
Java's larger radii, all-chunk scan, custom reference inventories or the
saved-world conversion job. [Pinned upstream command](https://github.com/LootrMinecraft/Lootr/blob/fef3d548482ce08ba43fa9acaeaac71bc842e9ed/common/src/main/java/noobanidus/mods/lootr/common/command/CommandLootr.java#L553-L616)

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
A request is not a saved job. Pending operator work is capped at 25 chunks across all levels,
is deduplicated with normal streaming work, and is discarded on unload
rather than forcing a chunk to remain resident.


## Recheck a bounded radius

Run `lootr force-radius <block position> <radius>` from the server console or
as a level-2 operator in player chat. A radius of 1 covers a 3 × 3 square of
chunks and 2 covers a 5 × 5 square. The center is the chunk containing the
position, using floor division for negative coordinates. Unloaded chunks
are skipped rather than opened or generated. A request with no loaded
chunks, an invalid radius, or a full queue changes nothing. Overlapping
requests share existing entries. A batch that would exceed the cap is
refused in full. The level processes up to four operator entries per tick.
Ordinary automatic queue entries retain their existing behavior. A chunk
also queued by streaming is scanned once at streaming priority when
automatic conversion is enabled, without using one of the four operator
slots. With automatic conversion disabled, only its operator request runs.

1. With automatic load conversion disabled, place eligible pending chests
   in the center chunk, a negative adjacent chunk and a diagonal chunk.
   Place another eligible chest two chunks away. Keep a stocked ordinary
   barrel, a named holder and a blacklisted loot table as controls.
2. Deny non-operator and command-block invocations. Reject radius 0 and 3
   and a valid radius around an entirely unloaded distant center. With
   radius 1, verify only eligible loaded chunks in the smaller square
   convert, seed metadata is exact, and no claim exists until a player
   opens a holder. With radius 2, check the outer eligible chest converts.
3. Withdraw A's private emerald while B's stays stocked. Requeue both
   scopes and repeat after a full stop/start with conversion disabled.
   Reopening A's depleted claim must not add items. Check B's claim, the
   ordinary diamond, and the signed seed. Repeat on a separately created
   v0.4.4 save with an existing private claim. Do not use real saves.

The Rust queue tests cover shared capacity, all-or-nothing batch admission,
overlapping requests, the per-tick budget, and unload cancellation.

The [headless runner](QA-LINUX.md) can also exercise `--radius` with either
native or Wasm packages. In a distant square, it uses one independent
vanilla ticket to load a holder at a corner. Fewer than 25 chunks must be
queued, the corner holder must convert, and the authority's Overworld
resident-chunk count must stay unchanged. The runner uses the count from
`server-status` because the vanilla `execute if loaded` predicate only
establishes readiness at the holder. After restart the corner holder's
signed seed and lack of private claims or drops must still agree.

The [Flowberry Windows driver](QA-FLOWBERRY-WINDOWS.md) accepts the same
`--radius` flag. Use trusted packages containing this command. Keep the
release and the fixture's prospective operator build separate.
