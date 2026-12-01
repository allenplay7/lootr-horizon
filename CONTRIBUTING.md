# Contributing

This port targets Horizon mod API 0.2 and Minecraft 26.3 at the revision pinned in `horizon-mod.toml`. Please use that build when reporting a gameplay bug. Include the Lootr release, Horizon revision, server log, reproduction steps, and whether the world was created in Horizon or imported from Java.

Issues are grouped by one behavior or API gap. A pull request should link its issue, describe the visible gameplay change, and include evidence from a disposable world for changes involving conversion, saved inventories, or timers. Keep upstream Lootr code attribution and avoid copying upstream art, which has a different license from its code.

The build commands are in [README.md](README.md). Run the format, Clippy, test, and official package checks before requesting review. The CI workflow runs source checks on every pull request.
