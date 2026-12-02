# Read-only preflight for Java Lootr worlds

This tool checks a **stopped copy** of a Java Minecraft 1.21.1 world against the
Lootr save layout at upstream revision `fef3d548482ce08ba43fa9acaeaac71bc842e9ed`.
It never edits a save, generates loot, imports claims, or makes a copy safe
to open in Horizon. Keep the original untouched. Do not open the Java
source in Horizon as a migration test.

From this repository with the pinned Rust toolchain and Python 3.12:

```powershell
python tools/sdk.py
cargo run --locked --manifest-path tools/save-preflight/Cargo.toml -- "C:\Path\To\Stopped Java World Copy"
```

The final argument is the folder containing `level.dat`, `data/lootr`, and
the Anvil `region` directory. The report shows dimension, position, table,
signed seed, proposed Horizon block state, and aggregate claim, empty-claim,
and stack counts. It also reports any matched refresh and decay timers as
remaining ticks from `level.dat`'s Overworld `Time` (not `DayTime`). A value of
zero means the timer is already due. The report does not print player UUIDs or
inventory contents.

- `MATCH` means the Java saved-data record agrees with the block entity at
  its saved location on type, Lootr UUID, loot table, and seed, and the
  section palette selects the same kind of Lootr block at that exact
  position. A private inventory with no remaining stacks still counts as
  an existing claim.
- `BLOCKED` means the input is missing, malformed, already has a Horizon
  Lootr payload, or uses an unsupported format. Do not discard such a
  container or re-create its loot from the table.
- Exit 0 means at least one metadata match and no detected refusal in the
  inspected records. Exit 1 means no matches or a refusal, including malformed
  timer buckets, populated legacy timer files, and active timers without a
  matched container. Cleared `-1` entries are ignored. Exit 2 means an
  invalid invocation or unreadable/unsupported world. None of these exits
  writes a world or certifies that every block or entity was inspected.

## Scope and remaining migration work

Supported diagnostic inputs are modern `newType` Java chest, trapped chest,
barrel, and shulker records with 27 slots, in the three vanilla dimensions.
The tool checks DataVersion 3955 on the world and relevant records and
checks the Lootr key/bucket layout. A Minecraft DataVersion does not
uniquely identify an installed Lootr release. The command follows claim
files to their recorded locations. It does not inventory unclaimed blocks
without claim files, classify team-owned UUIDs, or establish that the
destination can load every component or table. Block-state planning
preserves facing and chest waterlogging. It refuses joined chest halves
and leaves out the Java barrel's transient `open` property, which has
no destination equivalent. No block changes are applied.

A writer still needs to resolve the proposed state in the live destination
registry, upgrade Java item components against the pinned Horizon registries,
and handle unsupported entity, legacy, custom-inventory, and team cases
without silently losing claims. For a validated modern timer, it must add
the remaining ticks to the destination server's game time using checked
arithmetic, write the corresponding `lootr_refresh_at` or `lootr_decay_at`,
and verify the destination settings and due-timer behavior in game. The
pinned Horizon host uses a single game-time clock across dimensions. The
writer must produce a separate output copy and never replace the only
source. [#4](https://github.com/allenplay7/lootr-horizon/issues/4) stays open
until that writer and real game verification exist.

## Disposable verification fixture

The automated Rust test generates compressed Java-layout NBT and a small
Anvil region, with two owners, a depleted claim, a damaged item, a negative
seed, coordinates in a negative chunk, a future refresh, and an overdue
decay. Additional tests check Java's padded palette packing, refusal of
ordinary block states under stale Lootr records, and invalid, legacy or
unmatched timer data. The fixture compares bytes before and after the
preflight. This is synthetic data, not a world exported by an actual Java game.

For live validation, create a fresh 1.21.1 world with upstream Lootr at the
reference revision. Open a table-backed Lootr chest with two distinct players,
deplete one claim and leave a distinguishable stack in the other, then
save and stop. Run the preflight against a separate closed copy and compare
the count summary, seed and remaining timer ticks to the original. Compute a
future deadline relative to the stopped world's Overworld game time, and
confirm that an overdue timer is reported as zero. Also create an ordinary chest
and a custom reference-inventory chest to exercise the scope boundaries.
Once a writer exists, load only its output into a disposable pinned Horizon
instance and check both players' inventories, ordinary vanilla behavior,
restart persistence and no new item on reopening a depleted claim.
