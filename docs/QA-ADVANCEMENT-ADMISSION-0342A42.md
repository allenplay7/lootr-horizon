# Advancement admission on Horizon 0342a42

Lootr `0.4.7+hz.0342a42` for Minecraft 26.4.1 ships nine advancement definitions. The tested dedicated server skips all nine while loading data. The plain Lootr `0.4.7` release remains a separate Minecraft 26.3 target. Its Windows acceptance covered private milestones at 10, 25, 50 and 100 first claims. [26.3 Windows acceptance](https://github.com/allenplay7/lootr-horizon/actions/runs/48948149611)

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

Horizon supports dispatch through `PlayerRef::trigger_criterion` after definitions load. The registry graph validates them earlier. `Fields::advancement` calls `registered` for every trigger and rejects IDs outside the exported registry. The graph then skips the rejected mod files. This pin has a public custom-stat registrar and a criterion dispatcher, but no public criterion-type registrar to make those custom IDs visible to the registry graph. [Validator](https://github.com/horizon-rust/horizon/blob/0342a42bd8279d6d5ba4b06ef6f3271b797f5667/crates/horizon-client/src/game/administration/functions/registry_graph/fields.rs) · [Dispatcher](https://github.com/horizon-rust/horizon/blob/0342a42bd8279d6d5ba4b06ef6f3271b797f5667/crates/horizon-client/src/game/modding/native_criteria.rs)

## Upstream repair and acceptance

The Horizon loader and dispatcher need a shared contract for declared, mod-owned criterion triggers. Feed those declarations into validation before the first load and on reload, keeping identifier validation and rejection of misspelled vanilla triggers and undeclared mod triggers. Lootr can then declare its existing five IDs without changing advancement IDs, criterion names, reward semantics, first-claim accounting or data-pack conditions.

A vanilla block-use trigger can test a container location and saved statistic, but it observes a different event. It does not distinguish a new first claim from a repeat open at the same count. Using an operator grant would bypass the criterion conditions. Keep the current definitions and log diagnostic until the engine and port agree on supported custom triggers.

Once the engine fix is available, extend the existing `tools/check_linux_gameplay.py --looted-advancements` acceptance to the exact new native pin. Assert all nine entries load on boot and reload, and use a separate negative fixture for both a misspelled vanilla trigger and an undeclared mod trigger. Exercise the four personal container types with two players. Verify each milestone one claim below and at its threshold, that reopening never advances the count, and that milestone progress and private rewards survive restart. Observe player feedback individually.
