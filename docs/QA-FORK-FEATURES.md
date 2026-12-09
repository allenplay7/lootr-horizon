# Chunk preparation and personal appearance

This adapts the MIT-licensed [Craftorio fork](https://github.com/craftorio/horizon-lootr-public-fork/tree/b00af58297dadba4ab172ada77036a415e206bfa)'s automatic conversion and per-player appearance features to Minecraft 26.3, Horizon `11cd4438f756aa5ed1fb90802dfde0cf7a9e38be`, mod API 0.2 and the supplied Treasurework art. It retains the current build workflow and SDK.

## Behavior and limits

- Chunk load queues a read of that chunk for its level's next pre-tick. No world mutation occurs inside `chunk_load`: the host warns that departing chunks have already been copied for saving there.
- Only eligible, unopened vanilla chest, trapped chest, barrel and shulker block entities convert. Normal storage, locks, names, components, unknown metadata and malformed fields are left untouched by automatic conversion. Existing dimension and loot-table filters still apply. A paired chest requires its matching partner to be loaded.
- Automatic conversion creates no personal inventory, loot roll or timer deadline. The saved signed seed is retained. First-open conversion remains the fallback; setting `convert_on_chunk_load = false` disables only the automatic path. `disable_conversion = true` disables both paths.
- This is not a pre-fill hook. A hopper may unpack a vanilla container on the chunk's arrival tick before its queued conversion. Containers placed later in an already loaded chunk wait for a reload or manual open.
- All four Treasurework models select claimed/unclaimed artwork independently for the local viewer. A depleted claim stays claimed. Reset and refresh remove that claim and restore the unclaimed look. New holders cannot inherit a removed holder's claim flag.
- Shared update tags expose only `lootr_look_token`, an opaque holder identity. The appearance payload contains only the recipient's claimed positions and their holder tokens, with no other claimant UUIDs, private items, table IDs or seeds. It does not transmit a list of everyone who looted the container.
- Item resource definitions use the existing unclaimed artwork for inventory and overlay icons. No supplied texture or model is recolored or replaced.
- Appearance snapshots are bounded to 131,072 claimed holders per chunk and split into frames no larger than 32 KiB. At most eight frames per recipient/chunk and 128 frames overall are attempted per flush. Continuously changing chunks with more than 16,384 claimed holders can postpone completion of their visual snapshot; this changes no claim inventory or item ownership.

## Disposable verification

Use a new QA instance and the custom loot data pack from `tests/fixtures/custom-loot-pack`. Keep every save, control socket, screenshot and log in the QA area. Real saves are outside the test scope.

1. On published v0.4.4, place one unopened seeded chest, trapped chest, barrel and shulker. Confirm all remain vanilla without a click. Create a separate private claim for the host alone. Capture both players' views, save and exit the full host process.
2. Reopen that same disposable world with the candidate. Before any container interaction, require the four pending blocks to be Lootr, with the original tables/seeds, zero claims and no deadlines. Require stocked and empty ordinary storage, locked/named holders and a custom-metadata holder to retain their exact vanilla state/data.
3. Use the signed-in owner and Horizon's official local split-screen guest with a distinct UUID. Capture both views from the same position and direction. For each of the four types, one owner must see claimed artwork while the other sees unclaimed artwork. An empty claim must remain claimed. Check reset, real scheduled refresh, disconnect/reconnect and same-position replacement.
4. Verify private withdrawals and trapped-chest viewer power `0 → 1 → 2 → 1 → 0`, with normal shared storage unchanged. Persist a unique command-storage marker before saving and exiting the full host process.
5. Reopen the saved world. Require a new process identity, the same marker, UUIDs, table seeds, claims and inventories. Capture the private appearances again. Stocked and depleted instances of all four container kinds must each drop exactly one corresponding vanilla item in Survival, without private loot. Recovered placement must give empty ordinary storage to both players.
6. Verify an appearance payload's receiving UUID comes from its network context, malformed/stale snapshots are refused, chunk replacement clears old positions, and no public tag contains claim records. The Rust suite covers the protocol and holder identity; screenshots establish actual rendering.

Local split-screen is reported as split-screen. It does not establish authenticated two-process integrated-LAN, remote packet privacy or a dedicated-server gameplay pass. The owner has one licensed Minecraft account.

The local runner and all raw evidence are retained under `.build/lootr-win-20261208-183931/fork-feature-qa/`. Its initial and restart reports record automated observations separately from screenshot review. Passing a server NBT check alone is not a visual pass.
