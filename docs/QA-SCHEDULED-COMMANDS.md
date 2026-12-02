# Disposable-world check for scheduled Lootr commands

Use the package under test on the pinned Horizon build in a **new disposable world**, not a normal save. For deterministic deadline checks, freeze world time and advance it with `/tick sprint <ticks>`.

1. Start with `refresh_ticks = 60` and `decay_ticks = 180`. Place and open a waterlogged chest with a pending `minecraft:chests/simple_dungeon` loot table. Note its two deadlines with `/lootr status <pos>`. Advance a few ticks with the menu open.
2. Run `/lootr schedule-refresh <pos>`. Check that the refresh deadline is current game time plus 60, the decay deadline didn't change, and the claim and open menu survived. Run `/lootr schedule-decay <pos>` and check that it replaces only the decay deadline with current time plus 180.
3. Advance to the original refresh deadline. The menu and its loot should still be present. At the new deadline all saved claims should clear and the menu should close. The block and its decay deadline should survive the refresh.
4. Save and restart before decay. Check that the decay deadline is unchanged. Advance to it without reopening the chest. The position should become water and no private contents should drop.
5. On a filled ordinary chest, both commands should reject the target and leave its stored items alone. Restart with both durations set to zero. On a newly converted chest the schedule commands should report that they are disabled, with no stored deadline or change to its claim. The existing `/lootr decay <pos>` should still remove that chest immediately.

In integrated single-player, use the control socket to submit commands while the menu is open. On a dedicated test server, a second operator or the console can issue those commands instead.
