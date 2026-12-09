# Lootr for Horizon

An unofficial native Rust port of Lootr's personal structure loot for Horizon's Minecraft 26.3 build. Each player gets their own copy of a converted container's loot, and a world restart preserves what each player left behind. [Lootr upstream](https://github.com/LootrMinecraft/Lootr)

## Install and play

For the [published v0.4.3 prerelease](https://github.com/allenplay7/lootr-horizon/releases/tag/v0.4.3), use its November Horizon revision `0b14f8acfd97fa2c750e42795249dcc981178ca4`. The unpublished v0.4.4 source in this branch targets the December revision `11cd4438f756aa5ed1fb90802dfde0cf7a9e38be`. Both use Minecraft 26.3 and mod API 0.2, but their native packages cannot be interchanged. Add the matching `.hmod` to its Horizon instance and build its native mods. Multiplayer clients and servers need the same mod and Horizon build. Back up an existing world before enabling the mod because converted containers use this mod's block and block-entity IDs. [Horizon mod guide](https://playhorizon.dev/docs/make-a-mod) · [Pinned SDK inputs](reference/horizon-sdk/README.md)

Open an untouched, unlocked chest, trapped chest, barrel, or shulker box with a pending loot table. It converts at that position on first use. Eligible halves of a double chest convert individually, following Java Lootr's single-chest replacement behavior. Waterlogged chests retain their water. Colored shulkers use the shared Lootr shulker block, which drops an empty undyed shulker box. A converted trapped chest emits redstone power equal to its number of open personal menus, capped at 15. Converted containers give comparators a signal of 1 by default, matching upstream Lootr.

Each player rolls the same table separately when they first open that container. Click an item to move its stack to your inventory. Right-click takes one item. When a personal inventory is empty, reopening it stays empty unless refresh is enabled. Items cannot be deposited into the loot menu. Breaking a converted block drops an empty container and destroys its unclaimed loot.

Published v0.4.3 has a drop-table bug on its November 18 Horizon build. Breaking a converted container can yield no container item. The corrected tables are covered by the [disposable-world drop fixture](docs/QA-TRAPPED-MULTIPLAYER.md#restart-and-check-for-duplication).

Ordinary storage and containers whose loot has already generated keep their vanilla behavior. New conversions preserve a saved vanilla loot seed when present, but the host cannot use that seed or the opener's luck. It rolls the active data-pack table using the table's random sequence or the world's RNG. Existing player claims are not rerolled. [Open issues](https://github.com/allenplay7/lootr-horizon/issues) track Java save migration, entity and brushable loot, and integrations.

Converted blocks expose zero shared item slots to hoppers and other automation. Personal loot is available only through its owner's menu. See the [feature and integration matrix](docs/PARITY.md) for tested behavior and remaining gaps.

The native and WebAssembly packages include the supplied Treasurework models and textures. The default uses the unclaimed designs for everyone. Claimed designs are included for resource-pack customization and do not reveal a player's claims. The original [Treasurework resource pack](resourcepacks/Lootr-Treasurework-Horizon-26.3.zip) is available separately.

The first successful personal menu open for each supported container type earns a Lootr advancement. New first opens on distinct containers count toward personal milestones at 10, 25, 50 and 100. Reopens, loot refreshes, and operator resets do not add repeat credit. Existing claims can earn the type advancement on reopen without receiving new loot, but the milestone count is not backfilled. Toasts go only to the opening player, with no chat announcement or gameplay reward. See the [advancement fixture](docs/QA-PRIVATE-ADVANCEMENTS.md) and [combined LAN fixture](docs/QA-COMBINED-GAMEPLAY.md).

## Operator commands

These commands require operator level 2 and use the command's execution dimension. Single-target commands require a loaded Lootr container, except `prepare`, which requires an eligible vanilla container. Commands work from chat, functions, and the server console.

```text
/lootr status <pos>
/lootr inspect-claim <pos> <player-uuid>
/lootr openers <pos> [after-uuid]
/lootr opener-history <pos> [after-uuid]
/lootr prepare <pos>
/lootr inspect-area <from> <to>
/lootr prepare-area <from> <to>
/lootr reset-all <pos>
/lootr reset-player <pos> <online-player>
/lootr reset-uuid <pos> <player-uuid>
/lootr schedule-refresh <pos>
/lootr schedule-decay <pos>
/lootr decay <pos>
```

`status` reports the number of players who claimed loot and the saved timer deadlines in game ticks. `reset-all` clears all personal inventories; `reset-player` clears one online player's claim; `reset-uuid` accepts a canonical or 32-digit hex UUID so an offline player's claim can be cleared. Affected open menus close immediately. Reset commands keep the container's loot table and existing timer deadlines. The next open rolls fresh loot. `decay` removes the block without dropping its private inventories; a waterlogged chest leaves water behind.

`inspect-claim` reports whether the specified UUID has a saved claim and, if it cannot be read, a generic reason. It works for offline players and accepts the same UUID forms as `reset-uuid`. A fully looted claim still counts as saved. Inspection does not show any items, open a menu, reroll loot, or change the save. See the [operator permission fixture](docs/QA-CLAIM-INSPECTION.md).

`reset-player` and `reset-uuid` refuse a target with an ambiguous UUID key or a claim the running host cannot read. Refusal changes no saved data and closes no menu. The state of another player's claim does not prevent a targeted reset of a readable claim. `reset-all` validates every claim and the saved generation before replacing them. If any saved claim or the generation is unreadable, it changes none of the claims and leaves existing menus open. A legacy holder with no stored generation still supports `reset-all`.

`openers` lists up to eight current saved claim UUIDs, including offline players and spent claims, to the invoking operator only. Follow the suggested next-page command for more. The list shows no player names, item stacks or historical credit, and makes no changes. See the [disposable LAN check](docs/QA-CLAIM-INSPECTION.md#list-current-claims-without-reading-private-items).

`opener-history` lists the saved first-open records separately, with the same operator permission and pagination. It does not list pending opens or infer a history from current inventory slots. A reset can remove a current claim while leaving its first-open record. On an older save, a legacy claim might not have a record until the port accounts for it during a normal open, reset or refresh. Previously removed claims cannot be reconstructed. See the [history check](docs/QA-CLAIM-INSPECTION.md#distinguish-open-history-from-current-claims).

`prepare` converts one unopened vanilla single chest, trapped chest, barrel, or uncoloured shulker box that already has a pending loot table. It respects the same conversion filters, preserves the table and signed seed, and does not roll loot, create claims or timers, or open a menu. It refuses paired chests, ordinary storage, locks, custom data, and existing Lootr blocks. It is not Java Lootr's reference-inventory conversion.

`inspect-area` previews `prepare` eligibility in an inclusive box of at most 4,096 block positions. It skips unavailable positions without loading chunks, counts ineligible and already-converted blocks separately, and shows the first eight ready positions. It never changes a block or reveals private loot. Run `prepare` on a listed position to recheck and convert that target separately.

`prepare-area` applies the same pending-loot policy to every eligible block in a fully loaded box. It refuses the entire preflight if any position is unavailable or more than 32 containers are eligible. No claims, rolls, timers or menus are created. If a write fails, earlier successful conversions remain and later targets are not attempted. Inspect the area again before retrying. This is not a reference-inventory copy.

`schedule-refresh` and `schedule-decay` save or replace just the selected deadline using the current `refresh_ticks` or `decay_ticks` duration. The command is refused when that duration is zero. Scheduling does not change any loot or close any menus before the deadline. The existing `decay` command remains immediate.

If a saved timer is unreadable, `status` marks it as unreadable rather than disabled. Neither opening the holder nor ticking it replaces that record. An operator can deliberately replace just that timer with its schedule command.

## Refresh and decay

Edit `config/lootr-server.conf` for the instance or put a world-specific copy in that world's `serverconfig` folder. Both options are disabled by default. Values are whole server ticks. At 20 ticks per second, the example refreshes after 20 minutes and decays after one hour.

```ini
refresh_ticks = 24000
decay_ticks = 72000
timer_notify_ticks = 600
power_comparators = true
```

An enabled timer normally starts when the container is opened and saves its deadline with the container. By default, loaded Lootr blocks process deadlines each server tick, and an unloaded holder catches up when its chunk loads. Refresh clears the old personal inventories so everyone can roll again and closes any open loot menus. Decay removes the container without dropping its private loot and takes precedence when both timers can expire on the same action. Changing a duration applies to subsequently scheduled deadlines. A value of zero disables its timer.

To restrict new automatic timers, set `refresh_all = false` or `decay_all = false`.
With the global setting off, any match in that timer's `*_dimensions`,
`*_loot_tables`, or `*_modids` list starts the timer on open. For example,
`refresh_dimensions = minecraft:the_nether` only selects Nether holders
when the other refresh lists are empty. Use comma-separated IDs for
dimensions and tables, and bare table namespaces for `*_modids`. Changing
selectors does not cancel existing deadlines or restrict operator schedules.
Existing configs without these options keep the global behavior.

Set `replace_when_decayed = true` to leave an empty vanilla counterpart
when a decay deadline expires. It keeps the facing and chest waterlogging,
but not private items, pending loot, or the old Lootr title. It does not
drop a container item in addition to placing the block. The default is
still removal, and the immediate `/lootr decay` command uses removal
regardless of this setting. Both routes leave a holder unchanged if its
saved data contains a vanilla loot table, vanilla seed, or unexpected
shared inventory data.

Set `start_refresh_while_ticking = true` to start a refresh without another
open when an eligible loaded container already has confirmed private claims.
This is off by default and still requires a positive `refresh_ticks` and a
matching refresh selector. A prepared container with no claims will not start
the timer, and refreshing does not rearm the timer on an empty holder.
For decay, use the independent `start_decay_while_ticking = true` option
with a positive `decay_ticks` and a matching decay selector. It is also
off by default. Arming a deadline never closes a menu or discards loot.
An existing saved deadline, including one in an unrecognized format,
is not overwritten by either tick-start option.

`perform_refresh_while_ticking` and `perform_decay_while_ticking` also
work independently, and both default to true. Set one to false to defer
its expiry until a player next opens or clicks the holder's private menu.
This leaves the original deadline intact and does not disable arming.
Re-enabling tick expiry lets an existing overdue deadline run on the
next loaded tick.

If a due refresh encounters an unrecognized private owner, slot, or stack,
it keeps every claim and leaves the deadline overdue. This includes an
item whose mod is missing or a component the pinned item codec refuses.
A healthy claim remains accessible. Once the claims are readable again,
the same refresh can complete. Timed decay, including optional vanilla
replacement, also waits if a private claim is unreadable. Explicit operator
resets and immediate decay still intentionally discard private claims.

An opening player sees a private action-bar notice when a timer is within `timer_notify_ticks` (600 ticks by default, about 30 seconds at full tick rate). If both qualify, the nearer deadline is shown, with decay breaking ties. An expiry processed by the open action also gives private feedback. Tick-driven expiry stays silent. Set `timer_notify_ticks = 0` to silence notices without changing the timers.

Players do not need operator permissions to use `/lootr notices` to check their preference, `/lootr notices false` to mute their own timer notices, or `/lootr notices true` to restore them. The preference belongs to that player in this world's save. It does not change anyone else's notices, the server's notice limits, loot, or timer deadlines.

On a compatible client, a first new personal claim can show a small burst of particles near the container for the opener alone. To mute only this effect, set `first_claim_particles = false` in that client's `config/lootr-client.conf`. The setting defaults to true and reloads while the client is running. It does not change timer notices, advancement credit, inventories, or other clients. Older clients that do not support the optional cue still get their private inventory.

A server can opt in to sparse, owner-only hints with `ambient_unopened_particles = true` in the server config. The cue marks a nearby Lootr container with no saved claim for **that viewer**. It is off by default on the server. Each client can independently mute it with `unopened_particles = false` in `config/lootr-client.conf`. The optional pulse has no items or other players' state and does not affect first-claim sparks, ordinary storage or loot. This is a short-range hint, not Java's frustum-based particle field or player-specific textures.

Set `ambient_timer_particles = true` on the server to show nearby hints for active timers. Refresh is visible only to a viewer with their own saved, nonpending claim. Decay marks the container's shared deadline for nearby viewers and conveys no claim information. When both hints apply at the same container, the earlier timer wins and decay wins ties. A disabled or expired timer does not emit a hint. Each client can mute `refresh_particles` and `decay_particles` independently. These are visual cues only, not changes to timers or to existing action-bar notices.

Set `power_comparators = false` to make converted-container comparators output 0. When Horizon reloads the setting, converted containers notify nearby comparators on their next block-entity tick. Containers outside ticking range catch up when they resume ticking.

## Conversion filters

The server config also controls which unopened vanilla loot-table containers convert. The lists use comma-separated, namespaced IDs. Namespace lists use the part before `:`. Empty lists impose no restriction.

```ini
disable_conversion = false
dimension_whitelist = minecraft:overworld
dimension_blacklist =
modid_dimension_whitelist =
modid_dimension_blacklist =
loot_table_blacklist = minecraft:chests/abandoned_mineshaft
loot_modid_blacklist =
loot_table_forced_whitelist =
```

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

The default package command writes `dist/lootr-0.4.4.hmod` and its matching `.hmod.sha256`.
It validates the native archive and checks the extracted source for both native and WebAssembly targets.
Pass `--cli PATH` to use an existing build of the pinned CLI.

To build a separate compiled WebAssembly candidate for QA, install the pinned Rust components
and run the package script with `--wasm`:

```text
rustup toolchain install 1.99.1 --profile minimal --component rust-src --target wasm32-unknown-unknown
python tools/package.py --wasm
```

This writes `dist/lootr-0.4.4-wasm.hmod` and its own `.hmod.sha256`. The CLI checks the compiled
package, and the script checks that the packaged sources and resources match the checkout. Use
distinct disposable instances for the native and WebAssembly checks. The native package goes
through the launcher's native mod build. For WebAssembly, install the compiled package as a
regular Horizon mod and enable Lootr on both clients. Do not install both variants in one
instance because they share the same mod ID. Release support remains the native package unless
the release notes explicitly include the WebAssembly variant.

Compare the SHA-256 of each downloaded `.hmod` with its own sidecar before installing. On Windows,
`Get-FileHash -Algorithm SHA256 <path-to-hmod>` prints the digest. When both downloaded files are
in the same directory on Linux, use `sha256sum -c <filename>.hmod.sha256`.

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

[License and notices](NOTICE.md)
