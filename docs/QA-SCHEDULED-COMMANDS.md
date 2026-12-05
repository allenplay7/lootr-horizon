# Disposable-world check for scheduled Lootr commands

Use the package under test on the pinned Horizon build in a **new disposable world**, not a normal save. For deterministic deadline checks, freeze world time and advance it with `/tick sprint <ticks>`.

1. Start with `refresh_ticks = 60` and `decay_ticks = 180`. Place and open a waterlogged chest with a pending `minecraft:chests/simple_dungeon` loot table. Note its two deadlines with `/lootr status <pos>`. Advance a few ticks with the menu open.
2. Run `/lootr schedule-refresh <pos>`. Check that the refresh deadline is current game time plus 60, the decay deadline didn't change, and the claim and open menu survived. Run `/lootr schedule-decay <pos>` and check that it replaces only the decay deadline with current time plus 180.
3. Advance to the original refresh deadline. The menu and its loot should still be present. At the new deadline all saved claims should clear and the menu should close. The block and its decay deadline should survive the refresh.
4. Save and restart before decay. Check that the decay deadline is unchanged. Advance to it without reopening the chest. The position should become water and no private contents should drop.
5. On a filled ordinary chest, both commands should reject the target and leave its stored items alone. Restart with both durations set to zero. On a newly converted chest the schedule commands should report that they are disabled, with no stored deadline or change to its claim. The existing `/lootr decay <pos>` should still remove that chest immediately.

In integrated single-player, use the control socket to submit commands while the menu is open. On a dedicated test server, a second operator or the console can issue those commands instead.

## Select which containers start timers

The selectors apply to **new automatic deadlines** on private open.
Both `refresh_all` and `decay_all` default to `true` to preserve behavior
on existing Horizon configurations. With `false`, a matching dimension,
exact table ID, or table namespace is enough. Empty lists match nothing.
The tick duration must still be positive. Pending deadlines are not removed
or rewritten by changing the selectors. Explicit operator schedule commands
continue to work on any converted holder with the relevant duration enabled.

Use the `lootr_qa` data pack and two Survival players in a new disposable
pinned Horizon instance. Copy this configuration into that instance only:

```ini
refresh_ticks = 60
refresh_all = false
refresh_loot_tables = lootr_qa:chests/sample
decay_ticks = 120
decay_all = false
decay_dimensions = minecraft:the_nether
```

1. In the Overworld, place a pending chest with `lootr_qa:chests/sample`
   and one with `lootr_qa:chests/overflow`. Put the overflow table in a
   Nether chest too. Use different signed seeds and keep one ordinary
   vanilla barrel stocked with a diamond as the shared-storage control.
   Before opening, all three pending chests must have no Lootr timers.
2. Freeze world time at the fixture points. Open each as both players and
   record `/lootr status <pos>` and the signed seed. Only the Overworld sample
   starts a refresh. Only the Nether overflow chest starts a decay. The
   Overworld overflow chest still converts, but has no automatic deadline.
   Both players should see independent loot, never each other's withdrawals.
3. Stop the host before any deadline. Narrow the refresh selector by clearing
   `refresh_loot_tables` and restart with the same fixture, profiles and
   remaining settings. Check that the existing refresh and decay deadlines
   match the previous values. Advance time past both deadlines. The original
   selected claims refresh once and remain separate. Opening that chest
   again does not start a second automatic timer under the narrowed policy.
   The Nether chest disappears and drops no private items. The unselected
   Overworld overflow chest and ordinary barrel stay unchanged.
4. Schedule a refresh explicitly on the unselected Overworld overflow chest.
   It should get one deadline without changing either claim or ordinary
   storage. After expiry, stop and restart before reopening those claims.
   Check one new claim per owner, no repeated refill within one claim, no
   unexpected loose items, and the same one shared diamond.

For a separate namespace control, start a fresh disposable copy with
`refresh_loot_tables` empty and `refresh_modids = lootr_qa`. Both Overworld
tables now start refresh despite having different IDs. Setting `refresh_all`
back to `true` restores the existing global behavior. None of these cases
uses a structure tag or infers structure membership from a nearby start.
