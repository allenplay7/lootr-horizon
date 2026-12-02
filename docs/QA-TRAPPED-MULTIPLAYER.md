# Disposable-world check for trapped-chest viewers

This is the live acceptance fixture for [#6](https://github.com/allenplay7/lootr-horizon/issues/6).
The Rust tests cover session accounting, not Horizon's network events or redstone updates.
Do not mark the issue done until the live fixture passes.

## Set up

1. Create a new throwaway world in a separate instance. Install the same checked Lootr package and
   pinned Horizon build on the host and guest. Use an integrated server opened to LAN, with a real
   guest connection and a different player UUID. Do not use fake players or an existing save.
2. Enable the [fixture data pack](../tests/fixtures/custom-loot-pack) in this new world and confirm it
   with `/datapack list enabled`. Leave conversion enabled, with refresh and decay disabled. Use
   two nearby players with empty inventories in survival. Disable pause on focus loss if both
   clients are on one machine.
3. Make a stone floor at a clear, loaded test site. The commands below assume coordinates
   `0 100 0` and supported dust at `1 100 0`. If needed, move both players onto the floor
   before starting. Keep both within reach and keep other redstone away from the dust.

   Run these as the host:

   ```mcfunction
   /fill -3 99 -3 6 99 3 minecraft:stone
   /setblock 0 100 0 minecraft:trapped_chest[facing=north]{LootTable:"lootr_qa:chests/sample",LootTableSeed:-1234567890123L}
   /setblock 1 100 0 minecraft:redstone_wire
   /setblock 4 100 0 minecraft:chest
   /item replace block 4 100 0 container.0 with minecraft:diamond
   ```

## Measure power and isolation

Read the dust at `1 100 0` with Horizon's block inspector (`horizon-ctl block 1 100 0`) or
the debug crosshair. The server can also check a specific value with
`execute if block 1 100 0 minecraft:redstone_wire[power=2]` from its console. Use an observer
that can read the block without closing a player's menu. **Do not** switch a viewer to chat or
change neighboring blocks to force a read or update. Allow ticks for the menu and redstone to settle.

| Step | Expected dust power | Other assertions |
| --- | --- | --- |
| Before either player opens the trapped chest | 0 | It is still a vanilla trapped chest with a pending table. |
| Host opens and leaves the menu open | 1 | It converts to `lootr:lootr_trapped_chest`. The host sees one emerald, takes it, and has exactly one in their inventory. The menu is now empty. |
| Guest opens while the host is still viewing | 2 | The guest sees their own emerald. The host's menu stays empty. |
| Host closes with Escape | 1 | The guest's menu remains open with its emerald. |
| Guest disconnects without sending a menu-close input first | 0 | Terminate only the guest game process with the menu still open. The host, block and wire stay loaded. Do not close the menu or use Save and Quit on the guest. |

Reconnect the guest under the same UUID. Let the guest take the remaining emerald and click
the now-empty slot again. Check that the guest has exactly one emerald and cannot collect
another. Reopen the host's claim and verify it is still empty. Close both menus and check
power 0. Then open the ordinary chest from both clients. The host takes its diamond and the guest sees the shared slot empty. Verify the block
is still `minecraft:chest`.

## Restart and check for duplication

Save and stop the host with both Lootr menus closed. Restart the host game, reopen the same
disposable world, and rejoin with the same two UUIDs. Verify:

- The wire stays at 0 until a menu opens. Both personal claims open empty, and each player still
  owns exactly one emerald. Clicking the empty menus produces no additional items.
- The trapped chest still has its original seed metadata (`/data get block 0 100 0 lootr_table_seed`).
  The ordinary chest is still vanilla and its shared slot is empty.
- After closing the menus, break the converted trapped chest in survival. Pick up the drops
  in a clear area. There should be one empty trapped chest and no emerald drops. Place the
  dropped chest and open it to check that it is vanilla and empty.
- Repeat the break check with a fresh fixture trapped chest. Have both players open and close
  it without taking anything, so it has two saved emeralds. Breaking it must drop neither of
  those emeralds. Each player should still own exactly the one emerald taken earlier.

Record the package SHA-256, Horizon revision, both player identities, the five measured power
values, and the restart observations. If any step fails, preserve the disposable world and both
clients' logs before trying a fix.
