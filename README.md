# Lootr for Horizon

> **Compatibility preview 0.4.7+hz.0342a42** targets Horizon `nightly-2026-12-25-0342a42` for Minecraft Java 26.4.1. Run `python tools/sdk.py` and `cargo test --locked` to check this revision. The Windows launcher compiled this version alongside the other ports. Use a separate instance and a fresh world for testing. Earlier release downloads and gameplay results apply to their original builds.

**Personal advancements on 0342a42**  This branch includes a [server-side fix and multiplayer checks](docs/QA-ADVANCEMENT-ADMISSION-0342A42.md) for the nine definitions skipped by the tagged archive. Use the exact source revision when comparing builds.

An unofficial native Rust port of Lootr's personal structure loot for Horizon. Each player gets their own copy of a converted container's loot, and a world restart preserves what each player left behind. [Lootr upstream](https://github.com/LootrMinecraft/Lootr)

**Downloads** Â· [GitHub Releases](https://github.com/allenplay7/lootr-horizon/releases)

**Development** Â· [Completion checklist](docs/COMPLETION.md) Â· [Parity and test evidence](docs/PARITY.md)

The current [v0.4.7 prerelease](https://github.com/allenplay7/lootr-horizon/releases/tag/v0.4.7)
targets Horizon Nightly **2026-12-06 Â· 11cd443**, Minecraft **26.3**, and mod API **0.2**.
Both native and WebAssembly packages were checked on the pinned host with a
fresh disposable world, a stopped v0.4.6 save upgrade, two independent players,
private first-claim milestones, process restarts, and no duplicate payout.
[Flowberry gameplay](https://github.com/allenplay7/lootr-horizon/actions/runs/48948149611) Â· [Downloaded checksum verification](https://github.com/allenplay7/lootr-horizon/actions/runs/49054831273)
The port still has [open parity work](docs/COMPLETION.md).

## Install and play

Download **one** `.hmod` from a release that names your exact Horizon game
build. For `lootr-0.4.7.hmod`, use the launcher's native mod build step after
adding it to the instance. For `lootr-0.4.7-wasm.hmod`, install the compiled
Wasm package without a native build. A launcher update does not change the
target game build. Clients and servers should use the same Horizon build
and Lootr variant. Back up your save and stop the server before installing
or upgrading. Converted containers use Lootr-specific block and
block-entity IDs. Do not install both variants together. [Horizon mod guide](https://playhorizon.dev/docs/make-a-mod) Â· [Development SDK pin](reference/horizon-sdk/README.md)

An untouched, unlocked chest, trapped chest, barrel, or shulker box with a pending loot table converts after its chunk loads, on the next safe level tick. Automatic conversion leaves named, stocked, locked, malformed and custom-metadata containers untouched, honors the conversion filters, and creates no player claims or timer deadlines. The existing first-open conversion remains available. Eligible halves of a double chest convert individually when their matching partner is loaded. Waterlogged chests retain their water. Colored shulkers use the shared Lootr shulker block, which drops an empty undyed shulker box. A converted trapped chest emits redstone power equal to its number of open personal menus, capped at 15. Converted containers give comparators a signal of 1 by default, matching upstream Lootr.

This adapts the [Craftorio fork's load and appearance feature](https://github.com/craftorio/horizon-lootr-public-fork/tree/b00af58297dadba4ab172ada77036a415e206bfa) to the pinned SDK. The host requires world edits to wait until a later tick; an active hopper can unpack a vanilla container on its arrival tick before automatic conversion runs. This does not provide a first-tick automation guarantee. A pending container placed in an already loaded chunk converts on first use or after a chunk reload. [Disposable verification](docs/QA-FORK-FEATURES.md)

Each player rolls the same table separately when they first open that container. Click an item to move its stack to your inventory. Right-click takes one item. When a personal inventory is empty, reopening it stays empty unless refresh is enabled. Items cannot be deposited into the loot menu. Breaking a converted block drops an empty container and destroys its unclaimed loot.

Published v0.4.3 has a drop-table bug on its November 18 Horizon build. Breaking a converted container can yield no container item. The corrected tables are covered by the [disposable-world drop fixture](docs/QA-TRAPPED-MULTIPLAYER.md#restart-and-check-for-duplication).

Ordinary storage and containers whose loot has already generated keep their vanilla behavior. New conversions preserve a saved vanilla loot seed when present, but the host cannot use that seed or the opener's luck. It rolls the active data-pack table using the table's random sequence or the world's RNG. Existing player claims are not rerolled. [Open issues](https://github.com/allenplay7/lootr-horizon/issues) track Java save migration, entity and brushable loot, and integrations.

Nearby unopened and timer hints are off unless a server opts in. They appear only on the intended Horizon client and can be muted by cue type. [Configuration and disposable checks](docs/QA-AMBIENT-HINTS.md).

Converted blocks expose zero shared item slots to hoppers and other automation. Personal loot is available only through its owner's menu. See the [feature and integration matrix](docs/PARITY.md) for tested behavior and remaining gaps.

The native package uses the supplied Treasurework unclaimed or claimed design for each viewer independently, including barrels. A saved personal claim counts as claimed even when it is empty; resetting or refreshing that claim restores its unclaimed appearance. The private appearance channel sends only the receiving player's claimed positions, bound to an opaque holder token. Shared block-entity updates contain that token and no claimant UUIDs, loot tables or private items. The original [Treasurework resource pack](resourcepacks/Lootr-Treasurework-Horizon-26.3.zip) is available separately. Its art is retained byte-for-byte, and block item models provide inventory and overlay icons.

A private menu refuses unreadable saved claims instead of replacing them. Withdrawals move only what fits in the player's main inventory, leaving the rest in the claim. [Disposable private-claim checks](docs/QA-PRIVATE-CLAIMS.md).

## Operator commands

These commands require operator level 2. The position is in the command's execution dimension and must refer to a loaded, converted Lootr container. The two inspection commands work from player chat or the server console only. Other commands also work from functions.

```text
/lootr status <pos>
/lootr inspect-claim <pos> <player-uuid>
/lootr view-claim <pos> <player-uuid>
/lootr openers <pos> [after-uuid]
/lootr reset-all <pos>
/lootr reset-player <pos> <online-player>
/lootr reset-uuid <pos> <player-uuid>
/lootr preview-reset-area <from> <to> <player-uuid>
/lootr reset-area-uuid <from> <to> <player-uuid>
/lootr prepare <pos>
/lootr force-chunk <pos>
/lootr force-radius <pos> <1|2>
/lootr inspect-area <from> <to>
/lootr prepare-area <from> <to>
/lootr schedule-refresh <pos>
/lootr schedule-decay <pos>
/lootr decay <pos>
```

`inspect-claim` reads whether a UUID has a saved claim marker, including an offline or spent claim. `openers` lists up to eight canonical UUID markers at a time. Use the last shown UUID to fetch the next page. Neither command identifies players by name, reads item contents, changes a claim, or opens a menu. [Disposable inspection check](docs/QA-CLAIM-INSPECTION.md).

`view-claim` is disabled by default. Set `allow_claim_views = true` in the server configuration only if you want in-game level-2 operators to be able to see other players' saved items. The operator must be near the loaded holder. The command opens one read-only snapshot to the requesting player. It does not work from the console, functions, or command blocks, and it never rolls loot, changes a claim, starts a timer, or counts as opening a trapped chest. An empty spent claim can be viewed. A missing or unreadable claim is refused. The window closes if the saved claim changes, the holder becomes unreachable, or access is revoked. [Disposable claim-view check](docs/QA-CLAIM-INSPECTION.md#test-the-opt-in-saved-claim-view).

`status` reports the number of players who claimed loot and the saved timer deadlines in game ticks. `reset-all` clears all personal inventories; `reset-player` clears one online player's claim; `reset-uuid` accepts a canonical or 32-digit hex UUID so an offline player's claim can be cleared. A successful reset closes only the affected menus. A targeted reset refuses an unreadable or ambiguous saved claim without deleting it or closing its menu. See the [disposable targeted-reset check](docs/QA-TARGETED-RESET.md). Reset commands keep the container's loot table and existing timer deadlines. The next open rolls fresh loot. `decay` removes the block without dropping its private inventories; a waterlogged chest leaves water behind.

Use `preview-reset-area` from operator chat or the server console to count one player's resettable claims in the current dimension. The two corners are inclusive and may be given in either order. `reset-area-uuid` removes those claims together. Both commands refuse areas larger than 4,096 positions or containing more than 32 matching claims, an unloaded position, or an unreadable or ambiguous claim for that UUID. The preview changes nothing. The reset leaves ordinary containers, other playersâ€™ claims, stored loot tables and deadlines alone. It does not drop or grant items. Only the selected player's affected menu closes, and new loot rolls on their next open. See the [disposable area reset check](docs/QA-CLAIM-INSPECTION.md#bounded-area-reset).

Use `prepare` to convert a supported loaded vanilla container that still has its pending loot table. It preserves the signed seed, facing, supported state and any literal custom title without rolling loot or creating a claim. Stocked, locked, paired, styled-name and otherwise unsupported containers stay vanilla. `inspect-area` lists up to eight candidates without changing anything. `prepare-area` rechecks and converts up to 32 eligible blocks across at most 4,096 loaded positions. An unexpected write failure stops the batch and reports any earlier conversions. The host does not roll back earlier block swaps. [Disposable preparation fixture](docs/QA-CLAIM-INSPECTION.md#prepare-pending-vanilla-storage).

Use `force-chunk` to queue one already-loaded chunk for a conservative recheck. Use `force-radius` to include loaded chunks up to one or two chunks away, including diagonals. The queue processes up to four operator requests per level tick and refuses an entire request if it would exceed 25 outstanding operator chunks. This is an explicit operator action and works with automatic conversion on chunk load off. It still honors the global conversion switch and dimension, table and namespace filters. It never loads or generates chunks, rolls loot, resets claims or converts stocked storage. [Disposable queue fixture](docs/QA-FORCE-CHUNK.md).

`schedule-refresh` and `schedule-decay` save or replace just the selected deadline using the current `refresh_ticks` or `decay_ticks` duration. The command is refused when that duration is zero. Scheduling does not change any loot or close any menus before the deadline. The existing `decay` command remains immediate.

`reset-all` and overdue refresh preserve the saved generation if any claim is unreadable or if the saved generation has an unsupported format. An overdue refresh retains its existing deadline so it can run after the data or an unavailable item has been restored. [Disposable generation check](docs/QA-SCHEDULED-COMMANDS.md#refuse-to-erase-an-unreadable-generation).

## Refresh and decay

Edit `config/lootr-server.conf` for the instance or put a world-specific copy in that world's `serverconfig` folder. Both options are disabled by default. Values are whole server ticks. At 20 ticks per second, the example refreshes after 20 minutes and decays after one hour.

```ini
refresh_ticks = 24000
decay_ticks = 72000
power_comparators = true
```

An enabled timer starts when the container is opened and saves its deadline with the container. Loaded Lootr block entities check their deadlines each server tick; an unloaded one catches up when its chunk loads. Refresh clears the container's old personal inventories so everyone can roll again and closes any open loot menus. Its next deadline starts on the next open. Decay removes the container without dropping its private loot and takes precedence if both timers expire. Changing a duration applies to subsequently scheduled deadlines. A value of zero disables its timer.

By default, both automatic timers are global. To restrict one, set `refresh_all` or `decay_all` to `false` and use that timer's `_dimensions`, `_loot_tables` and `_modids` lists. A match in any one list is enough. Dimension and table lists take complete namespaced IDs. The mod-ID list matches the saved loot table's namespace. With all three lists empty and `_all = false`, that timer does not start automatically. Narrowing the lists does not cancel an existing deadline or prevent an explicit operator schedule. [Disposable timer selection check](docs/QA-SCHEDULED-COMMANDS.md#restrict-new-automatic-deadlines).

Set `power_comparators = false` to make converted-container comparators output 0. When Horizon reloads the setting, converted containers notify nearby comparators on their next block-entity tick. Containers outside ticking range catch up when they resume ticking.

## Conversion filters

The server config also controls which unopened vanilla loot-table containers convert. The lists use comma-separated, namespaced IDs. Namespace lists use the part before `:`. Empty lists impose no restriction.

```ini
disable_conversion = false
convert_on_chunk_load = true
dimension_whitelist = minecraft:overworld
dimension_blacklist =
modid_dimension_whitelist =
modid_dimension_blacklist =
loot_table_blacklist = minecraft:chests/abandoned_mineshaft
loot_modid_blacklist =
loot_table_forced_whitelist =
```

Set `convert_on_chunk_load = false` to keep conversion on manual first use only. Changes to this setting apply to subsequent chunk loads; already loaded chunks are not scanned on config reload.

A nonempty dimension whitelist admits only listed dimensions. Either dimension blacklist then rejects its matches. A loot table on the table blacklist stays vanilla unless also on the forced whitelist; a blacklisted loot-table namespace still rejects it. These rules apply only when a vanilla block would convert. Changing them does not revert containers already converted. An invalid startup config pauses new conversions; a rejected reload keeps the last valid settings. Structure generation conversion and upstream's other policy options remain [tracked](https://github.com/allenplay7/lootr-horizon/issues/15).

## Build locally

Install Rust through rustup and Python 3.12 or newer. Run the commands from the repository root. The bootstrap verifies the included SDK archive against the original SDK index.

```sh
python tools/sdk.py
cargo fmt -- --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
cargo install --locked --debug --git https://gitlab.com/horizon-rust/horizon --rev 11cd4438f756aa5ed1fb90802dfde0cf7a9e38be cargo-horizon-mod
python tools/package.py
```

The package command writes `dist/lootr-<version>.hmod` and its SHA-256. Pass `--cli PATH` to use an existing build of the pinned CLI. The script validates the actual archive and checks the extracted source for native and WebAssembly builds.

### Run gameplay checks

The [Linux headless fixture](docs/QA-LINUX.md) installs Lootr on a real
Horizon dedicated server and drives two local clients. It checks a fresh world,
private claims across restart, and a save upgrade when given an older package.
It supports both Wasm and API-only Linux native source archives.
Use the [Flowberry Windows fixtures](docs/QA-FLOWBERRY-WINDOWS.md) for
executable preflight and installed dedicated-server gameplay. The
[interactive LAN fixture](docs/QA-TRAPPED-MULTIPLAYER.md) separately tests
an authenticated remote client and trapped-chest behavior.

### Verify assets after publication

Record the checksums from the verified build **before** uploading. From the
matching release source checkout, run the following after publication and retain the
JSON result with the release evidence. This example verifies the published
v0.4.3 native package against its previously verified digest.

```powershell
python tools/check_published_release.py --version 0.4.3 --native-sha256 c4ce4e96af28cf4277c63d86d5aedc3e9aa73dc88949802f4cee71a9d51c8a02 --download
```

Substitute the new version and its own recorded digest for a new release.
If the release also ships WebAssembly, add `--wasm-sha256` with that
variant's pre-upload digest. The verifier retrieves each package and its
own checksum file independently and checks both against the recorded
build. It also checks the release version and intended Horizon pin in the
archive. To verify an already downloaded pair instead, replace
`--download` with `--directory C:\Fixtures\DownloadedRelease`.
Use a fresh download for post-publication evidence, not files from
`dist`. This verifies published bytes but does not install a package or
replace the live Windows fixture.

For a [Horizon registry submission](https://gitlab.com/horizon-rust/horizon-mods),
build `cargo-horizon-mod` from the registry's current
[`.github/horizon-rev`](https://gitlab.com/horizon-rust/horizon-mods/-/blob/main/.github/horizon-rev)
and add `--registry-cli PATH`. The verifier runs that check on the same
SHA-256-verified bytes and retains the registry report in the output. Run it
against the built assets before upload with `--directory dist`, then against
the fresh GitHub download with `--download`. The registry checker and the
SDK used to build Lootr have separate pins. A successful package check does
not prove a native build, an installation, or gameplay compatibility.

[License and notices](NOTICE.md)
