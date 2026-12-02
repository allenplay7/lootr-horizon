Lootr comparators now follow a live change to `power_comparators` without a manual block update. A disposable Horizon world verified both direct and through-block comparators went 1 → 0 → 1 while private loot stayed intact and survived a restart.

New conversions also preserve the vanilla `LootTableSeed` when it is present. The pinned Horizon host cannot use this saved seed or opener luck for rolling yet. A custom data-pack fixture verified a blacklisted chest stayed vanilla and a converted chest kept separate claims for two players.

Eleven Rust tests, pull-request CI, and the pinned Horizon archive and native/WebAssembly source checks passed. This prerelease targets Minecraft 26.3, Horizon revision `0b14f8acfd97fa2c750e42795249dcc981178ca4`, and mod API 0.2. See #22 and #23.
