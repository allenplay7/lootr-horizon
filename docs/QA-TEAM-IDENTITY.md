# Scoreboard team identity controls

This diagnostic exercises Horizon's team damage predicate and named team lookup. It never causes a hit, edits a team, reads a claim, or changes Lootr. The companion gameplay checks test the existing **personal** claims, not team-shared loot.

Use Minecraft 26.3 and the exact Horizon revision in the [probe manifest](../tests/fixtures/team-identity-probe/horizon-mod.toml), with the matching Lootr candidate. Use a new disposable world and three distinct player identities in survival. Park any player not using a menu away from the chest so interaction rays cannot hit them. Copy the [single-emerald data pack](../tests/fixtures/custom-loot-pack) into that world's `datapacks` folder. To build the separate server-side fixture, run `python tools/team_identity_probe.py --cli <path-to-pinned-cargo-horizon-mod>`. Add `--wasm` for `dist/lootr_team_identity_probe-wasm.hmod` instead of the native source archive. Install only one probe backend and only in the disposable instance. Start the host with `--game-tests`.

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

## Test whether a named team handle identifies a lifetime

1. With the same lime-wool marker loaded, create a second empty team using
   `/team add qa_other`. As an operator run `/lootr-team-lifetime-probe remember`
   to checkpoint `qa_team` in memory. `compare` reads `qa_team` again and
   `control` reads `qa_other`. The first should report `same handle`, the second
   `distinct handle`. A guest and a world without the fixture marker must be
   refused. The probe does not serialize the handle or edit scoreboard state.
2. Change `qa_team`'s display label or add a member. Verify `compare` still
   shows `same handle`. Stop and restart the disposable world. `compare` should
   say `no checkpoint` because the witness is process-local, while `remember`
   should still find the saved team. Verify its membership independently.
3. After remembering the reloaded team, remove `qa_team` and run `compare`
   before recreating it. It should say `no current team`. An attempt to
   `remember` during this gap must not delete the checkpoint. Create another
   team with the same internal name and a different member pair. Run `compare`
   again. If it says `same handle`, the old handle and the new team compare
   equal even though they belong to different lifetimes. Do not key private
   loot on this handle or use a mutating `team_join` as a membership read.

## Keep personal and ordinary storage as controls

Before the restart, place a fresh vanilla chest with `{LootTable:"lootr_qa:chests/sample",LootTableSeed:-1234567890123L}`. Let A, B and C open it under their own identities. Have B and C each take exactly their own emerald and A leave theirs untouched. Verify A's claim is unaffected by both takes. Also put a diamond in a separate ordinary chest and verify it remains shared.

Repeat after the restart and team-name reuse. B and C must still have empty claims and exactly one emerald apiece. A must still see the original emerald and have no emerald in their player inventory. The ordinary diamond must be unchanged and there must be no loose items. These are compatibility checks for the current save schema, not a proposal to reinterpret a player's existing claim as a team claim.

## What would unblock team loot

The published v0.4.3 control and the damage probe were run with three live players
on the November `0b14f8a` Linux host. With friendly fire enabled, the teammate
pair was indistinguishable from either unrelated pair. After a host restart,
recreating the deleted team under its previous internal name gave the same
refused result for its new teammate pair. Both spent personal claims stayed
empty, the remaining personal claim stayed stocked, and the shared diamond
was unchanged. The Windows CI probe check compiles the diagnostic and runs
its Rust tests, but does not replace the installed three-player Windows run.

Java Lootr's default resolver hashes the scoreboard's internal name, not its display label. The December SDK adds named team lookup and mutators, but no structured read from player to team or team lifecycle callbacks. The pinned host resolves `TeamRef` by a world-open epoch and an internal name, not by a persisted ID for one lifetime of the team. Imposing a special friendly-fire setting or parsing command feedback would not establish stable identity. [Upstream resolver](https://github.com/LootrMinecraft/Lootr/blob/fef3d548482ce08ba43fa9acaeaac71bc842e9ed/common/src/main/java/noobanidus/mods/lootr/common/impl/team/MinecraftDefaultTeamResolver.java#L48-L67) · [December host lookup](https://gitlab.com/horizon-rust/horizon/-/blob/11cd4438f756aa5ed1fb90802dfde0cf7a9e38be/crates/horizon-client/src/game/modding/native_teams.rs#L55) · [December SDK team value](https://gitlab.com/horizon-rust/horizon/-/blob/11cd4438f756aa5ed1fb90802dfde0cf7a9e38be/crates/horizon-mod-vocab/src/entity/types.rs#L1781)

The safe contract is structured membership lookup with a persisted team ID that survives display-name changes and restart but is never reassigned after deletion. An authoritative lifecycle feed could instead let Lootr maintain such IDs. The implementation still has to recheck membership when transferring items from an already open menu and define a separate explicit team reset. The existing personal UUID keys should stay personal. [Issue #14](https://github.com/allenplay7/lootr-horizon/issues/14)
