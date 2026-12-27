# Advancement admission on Horizon 0342a42

The original Lootr archive `0.4.7+hz.0342a42` for Minecraft 26.4.1 ships nine advancement definitions. The tested dedicated server skips all nine while loading data. The plain Lootr `0.4.7` release remains a separate Minecraft 26.3 target. Its Windows acceptance covered private milestones at 10, 25, 50 and 100 first claims. [26.3 Windows acceptance](https://github.com/allenplay7/lootr-horizon/actions/runs/48948149611)

## Reproduction and cause

A static check compared every advancement JSON in the tagged checkout with the published archive. All nine matched. The prepared 26.4.1 runtime exported 58 entries in `registries.json` under `minecraft:trigger_type.entries`. It contained none of Lootr's five identifiers. The server log named the same missing triggers:

| Definition | Unknown trigger |
| --- | --- |
| `1chest` | `lootr:chest_opened` |
| `trapped_chest` | `lootr:trapped_chest` |
| `1barrel` | `lootr:barrel_opened` |
| `1shulker` | `lootr:shulker_opened` |
| `root` | All four container triggers |
| `10loot`, `25loot`, `50loot`, `100loot` | `lootr:score` |

Horizon supports dispatch through `PlayerRef::trigger_criterion` after definitions load. The registry graph validates them earlier. `Fields::advancement` calls `registered` for every trigger and rejects IDs outside the exported registry. The graph then skips the rejected mod files. This pin has a public custom-stat registrar and a criterion dispatcher, but no public criterion-type registrar to make those custom IDs visible to the registry graph. [Validator](https://github.com/horizon-rust/horizon/blob/0342a42bd8279d6d5ba4b06ef6f3271b797f5667/crates/horizon-client/src/game/administration/functions/registry_graph/fields.rs) Â· [Dispatcher](https://github.com/horizon-rust/horizon/blob/0342a42bd8279d6d5ba4b06ef6f3271b797f5667/crates/horizon-client/src/game/modding/native_criteria.rs)

## Port fix for 0342a42

This branch uses the registered `minecraft:impossible` trigger as a placeholder. The server awards a named criterion to the owner after the personal menu opens. It uses the same four container kinds and the same saved first-claim statistic as the original dispatch. A repeat visit can unlock a missing container badge. It cannot increment the score. The four milestone checks run only on a new claim at exactly 10, 25, 50 or 100. They do not backfill older claims.

The native build stages Rust source separately from the data directory. A test compares every bundled JSON file with its compiled template. A reload listener checks the winning file for each ID and publishes the resulting mask when the reload commits. A missing or edited definition, even one with only whitespace changes, opts that ID out of the direct awards. Packs providing a replacement are responsible for their own criteria. Existing mod-trigger dispatch remains available on hosts that accept it.

## Windows multiplayer checks

A loopback dedicated server and a matching client ran the combined Horizon Infinity Workshop setup on Minecraft 26.4.1. Three offline identities joined one at a time in Survival. An operator supplied 100 containers with vanilla dungeon loot tables. The driver used the guest's normal interactions. No command granted advancements or changed claim counts.

* Guest A opened a chest, trapped chest, barrel and shulker box, then 96 more barrels. All four type badges and the root completed. The count milestones were locked at 9, 24, 49 and 99 and unlocked at 10, 25, 50 and 100.
* After a data reload, Guest B opened the same four types at the same positions. Both players reopened all four without increasing their scores or changing the saved claims.
* After a full server restart, both guests reconnected. All 104 per-player claim payload hashes matched. The saved statistics were 100 and 4. Lootr recorded nine and five completed advancements. The pack's separate Frontier ladder recorded five and one.
* A temporary data pack changed the title of the chest advancement. Guest C opened the chest and earned the root but no chest badge. Disabling that pack and reopening the chest earned the badge with the statistic still at one.

The nine advancement load errors from the original build disappeared. This checks saved progress and personal data on Windows. Individual toast rendering, Linux multiplayer, migration and simultaneous connections with this revision remain unverified.
