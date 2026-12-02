Lootr for Horizon 0.4.2 adds operator commands to schedule refresh or decay for a loaded Lootr container. They use the configured duration, leave existing loot and menus alone until the deadline, and don't change the immediate `/lootr decay` command.

Nine Rust tests, pull-request CI, and the official Horizon archive and source checks passed. A disposable world verified deadline replacement, menu closure, saved decay across restart, waterlogged decay, and preservation of a filled vanilla chest.

Requires Minecraft 26.3, Horizon revision `0b14f8acfd97fa2c750e42795249dcc981178ca4`, and mod API 0.2. Back up worlds before upgrading. See #21 and #17 for details.
