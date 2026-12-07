# Scoreboard team identity controls

This diagnostic exercises Horizon's team damage predicate. It never causes a hit, edits a team, reads a claim, or changes Lootr. The companion gameplay checks test the existing **personal** claims, not team-shared loot.

Use the published Lootr v0.4.3 and the pinned Horizon 26.3 host `0b14f8acfd97fa2c750e42795249dcc981178ca4`. Use a new disposable world and three distinct player identities in survival. Park any player not using a menu away from the chest so interaction rays cannot hit them. Copy the [single-emerald data pack](../tests/fixtures/custom-loot-pack) into that world's `datapacks` folder. To build the separate server-side fixture, run `python tools/team_identity_probe.py --cli <path-to-pinned-cargo-horizon-mod>`. Install `dist/lootr_team_identity_probe.hmod` only in the disposable test instance. Start the host with `--game-tests`.

## Test the API against real memberships

1. In the Overworld, as a level-2 operator, run `/lootr-team-identity-probe <left> <right>` with two different online fixture players. It should refuse without a lime-wool marker at `0 100 0`. Place that marker in the loaded chunk. A level-0 guest and a pair using the same player twice should still be refused. The probe reports only the policy result in each direction, never player data.
2. Call the three players A, B and C. Run `/team add qa_team` and `/team join qa_team <name>` separately for A and B. Leave C unteamed. Use `/team list qa_team` to verify the control. Compare all three pairs at each step.

   | Scoreboard control | A and B | A and C | B and C |
   | --- | --- | --- | --- |
   | Before players join | Permitted | Permitted | Permitted |
   | A and B join, friendly fire enabled | Permitted | Permitted | Permitted |
   | `/team modify qa_team friendlyFire false` | Refused | Permitted | Permitted |
   | `/team modify qa_team displayName "Renamed QA Team"` | Refused | Permitted | Permitted |
   | Restore `friendlyFire true` | Permitted | Permitted | Permitted |

3. Turn friendly fire off again and leave the renamed team in place. Save, exit the host process, and relaunch the same disposable world. Reconnect the same three identities. Verify the renamed display label, the A/B membership, and all three policy readings. Remove B with `/team leave <name>`. Then remove `qa_team` and create a new team using exactly the same internal name. Join A and C, turn friendly fire off, and confirm that A/C now gives the old same-team response while A/B no longer does. A name can survive a label change or be reassigned after a deletion. The predicate does not tell a caller which team lifetime produced a response.

## Keep personal and ordinary storage as controls

Before the restart, place a fresh vanilla chest with `{LootTable:"lootr_qa:chests/sample",LootTableSeed:-1234567890123L}`. Let A, B and C open it under their own identities. Have B and C each take exactly their own emerald and A leave theirs untouched. Verify A's claim is unaffected by both takes. Also put a diamond in a separate ordinary chest and verify it remains shared.

Repeat after the restart and team-name reuse. B and C must still have empty claims and exactly one emerald apiece. A must still see the original emerald and have no emerald in their player inventory. The ordinary diamond must be unchanged and there must be no loose items. These are compatibility checks for the current save schema, not a proposal to reinterpret a player's existing claim as a team claim.

## What would unblock team loot

The published v0.4.3 control and this probe were run with three live players
on the exact pinned Linux host. With friendly fire enabled, the teammate
pair was indistinguishable from either unrelated pair. After a host restart,
recreating the deleted team under its previous internal name gave the same
refused result for its new teammate pair. Both spent personal claims stayed
empty, the remaining personal claim stayed stocked, and the shared diamond
was unchanged. The Windows CI probe check compiles the diagnostic and runs
its Rust tests, but does not replace the installed three-player Windows run.

Java Lootr's default resolver hashes the scoreboard's internal name, not its display label. The pinned Horizon host has a matching internal name and member list but no durable ID for a team lifetime. The SDK exposes the damage policy without a structured player-to-team lookup or team lifecycle callbacks. Imposing a special friendly-fire setting or parsing command feedback would not establish stable identity. [Upstream resolver](https://github.com/LootrMinecraft/Lootr/blob/fef3d548482ce08ba43fa9acaeaac71bc842e9ed/common/src/main/java/noobanidus/mods/lootr/common/impl/team/MinecraftDefaultTeamResolver.java#L48-L67) · [Pinned team model](https://github.com/Cha0sCollective/Horizon/blob/0b14f8acfd97fa2c750e42795249dcc981178ca4/crates/horizon-client-core/src/scoreboard.rs#L499-L529) · [Pinned SDK predicate](https://github.com/Cha0sCollective/Horizon/blob/0b14f8acfd97fa2c750e42795249dcc981178ca4/crates/horizon-mod-vocab/src/host/entities.rs#L207-L220)

The safe contract is structured membership lookup with a persisted team ID that survives display-name changes and restart but is never reassigned after deletion. An authoritative lifecycle feed could instead let Lootr maintain such IDs. The implementation still has to recheck membership when transferring items from an already open menu and define a separate explicit team reset. The existing personal UUID keys should stay personal. [Issue #14](https://github.com/allenplay7/lootr-horizon/issues/14)
