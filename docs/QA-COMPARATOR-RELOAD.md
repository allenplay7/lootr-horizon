# Disposable-world check for comparator config reload

Use the pinned native build in a disposable world. Start with `power_comparators = true` in the active Lootr server config.

1. Open a chest with a pending loot table to convert it, then close its menu. With the chest still loaded, place one comparator reading it directly and another reading it through one full solid block. Check that both output 1.
2. Change only the config file to `power_comparators = false`. Leave the circuits untouched. Allow Horizon to poll the file and tick the block entity and comparators. Both outputs should fall to 0.
3. Change only the config file back to `true`. Both outputs should return to 1 without block placement, menu use, or restart.
4. Reopen the chest and confirm the player's saved loot did not change. Save and restart and confirm the comparator setting and personal loot persist.

This check does not exercise simultaneous viewers or disconnects on a trapped chest.
