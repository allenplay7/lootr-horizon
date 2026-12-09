# Disposable vehicle API check

This standalone fixture investigates [#2](https://github.com/allenplay7/lootr-horizon/issues/2)
on the Horizon version in [the manifest](../horizon-mod.toml). It does not convert
vehicles, roll loot, replace vanilla menus, or provide personal vehicle inventories.
Do not include it in a Lootr release or install it in a save you intend to keep.

```powershell
python tools/vehicle_probe.py --cli C:\path\to\cargo-horizon-mod.exe
```

Add `--wasm` to build `dist/lootr_vehicle_probe-wasm.hmod` instead of the native
source archive. Install only one probe backend in the disposable instance.

Install the chosen probe archive on a disposable authority launched with
`--game-tests`. Connect a distinct remote TCP LAN player. The probe listens only
on the server and only for main-hand clicks on marked vanilla storage vehicles.
It writes one codec-backed, non-synced integer on the target and reports the
previous and new counter only to the acting player. It saves neither an account
identifier nor an item and does not cancel the interaction.

## Actor, persistence, and vanilla controls

1. On a safe floor, summon `minecraft:chest_minecart`,
   `minecraft:hopper_minecart`, and `minecraft:oak_chest_boat` in separate cells.
   For each test target, supply this NBT on summon:

   ```text
   {Tags:["lootr_vehicle_probe"],Items:[{Slot:0b,id:"minecraft:diamond",count:1}]}
   ```

   Summon a second, **untagged** chest minecart with one ordinary iron ingot as
   a negative control. Keep the containers far enough apart to click one at a time.
2. With empty hands and out of spectator mode, have the host and guest open
   each marked vehicle in turn. Use the minecarts normally and sneak-use the
   chest boat. Standing use can mount a boat instead of opening its storage.
   Only the host should see `0 -> 1` for their
   click, only the guest should see `1 -> 2` for theirs, and the target kind
   must match. Both see the same normal vanilla inventory. The guest takes
   its one shared diamond. The host reopens the vehicle, sees `2 -> 3` and an
   empty inventory. Check the untagged minecart still opens with its ingot and
   gives no probe message. Check that the guest has exactly three diamonds
   and that the host acquired none.
3. Stop and restart the authority with `--game-tests`. Reconnect the same
   guest and open each target. The guest should see `3 -> 4` and an empty
   vanilla menu. The three diamonds must remain in that guest's inventory.
   A long-distance unload and return with both players is a separate check
   and does not substitute for stopping the process.
4. Stop and restart without `--game-tests`. Open the tagged vehicles again.
   They should have normal empty menus but never report a probe result.
   Restart with game-test mode enabled and ensure the next click still reads
   `4 -> 5`. In particular, a disabled probe must not write silently.

An unavailable actor or attachment is not a pass. An actor failure is logged
without identity data and leaves the counter unchanged. Vanilla menus continue
to open after either failure.

## Check whether automation bypasses the player click

1. Install the [one-emerald data pack](../tests/fixtures/custom-loot-pack) in
   the disposable world. Summon a new tagged chest minecart directly above
   a site where a hopper can be placed. Use
   `{Tags:["lootr_vehicle_probe"],LootTable:"lootr_qa:chests/sample",LootTableSeed:-1234567890123L}`.
   Confirm the pending table is present with `/data get entity` and do not
   open the cart or read its inventory with an item command.
2. Place a hopper underneath. If the hopper gets the emerald and the cart
   loses its table without a click, the interaction hook cannot protect
   that conversion path. The first click should still report `0 -> 1` and
   open an ordinary empty cart. Neither player should receive the emerald
   from this test.

## Check tick, removal and player-open fill receipts on the December host

Use an Overworld disposable fixture with the same one-emerald table and
`--game-tests`. Force-load the test area and place lime wool at `0 100 0`.
Build a solid floor at y=99 and keep the three vehicle sites apart.
All pending vehicles use `LootTable:"lootr_qa:chests/sample"` and
`LootTableSeed:-802L`. Read the bounded, process-local receipts with the operator command
`/lootr-vehicle-fill-receipts`. Check that it reports `armed=true` and
`count=0` before starting. The probe reads the rolled list without changing it
and reports no entity or player ID.

| Test vehicle and site | What to do | Expected receipt |
| --- | --- | --- |
| Hopper cart at `2.5 100 2.5` | Spawn it above a solid floor and do not open it. Once it ticks, verify the emerald is in its shared inventory and the table is absent. | `site=tick opener=false single_count=1` |
| Chest boat and chest cart at `5.5 -129 2.5` and `5.5 -129 4.5` | Spawn each under the Overworld removal threshold. Confirm each disappears without a click. | One `site=void opener=false single_count=1` per vehicle |
| Chest cart at `8.5 100 2.5` | Verify the pending table, then add a hopper directly below. Check that the hopper takes the one emerald, while the cart is empty and has no table. | `site=access opener=false single_count=1` |
| Chest cart at `8.5 100 5.5` | Have B open it and take the emerald. A can then open the same cart but must get nothing. | `site=access opener=true single_count=1` |

Use a separate eligible chest to exercise Lootr itself. A leaves their
personal emerald untouched and B takes theirs. Keep a separate ordinary chest
with one diamond. Save, stop the process and restart the same fixture with
both original identities. The hopper, ticked cart, ordinary chest and A's
private claim still retain their items, the two spent inventories stay spent,
and the probe produces no new vehicle fill receipt. Confirm it is still
armed by spawning a separate new pending hopper cart at `2.5 100 4.5` after
checking the old save. The new cart must produce one positive tick receipt. Do not infer pre-fill
access from any of these receipts. They happen after the engine consumed the
pending metadata and rolled the table. Do not infer that an item spilled
below the world was collectable merely from the roll or vehicle removal.

## Observed on the pinned host

On native Linux Horizon 26.3 at `0b14f8a`, both players resolved correctly on
all three vehicle types and only the acting player received the reply. Each
counter survived a full process restart and remained unchanged with
`--game-tests` off. The untagged cart remained ordinary. The guest withdrew
exactly three diamonds in total, the host got none, and those shared slots
remained empty after restart. In the pending-cart control, the hopper took
the only emerald before either player clicked. The first click still advanced
the marker from zero. This is evidence about vanilla controls and probe markers,
not about player-private loot. The Windows and Linux CI jobs compile and test
the separate probe, not an installed world. The Windows world rerun is pending.

On the signed December `11cd4438` Linux server with exact merged v0.4.5
WebAssembly, two separate offline TCP clients repeated all four receipt
routes above. Tick, void and hopper access all rolled without an opener.
Actor counters persisted and remained private. The ordinary cart's emerald
was shared and could only be withdrawn once. The guest also withdrew their
one separate private chest emerald. After a full server restart neither
stock refilled, the other player's private chest stayed stocked, and the
ordinary chest retained its diamond and the private chest its signed seed.
A new hopper cart produced a fresh tick receipt while old vehicles produced
none. The below-world observation establishes a roll and removal, not a
collectable spill. This was not a Windows native run.

## What needs to change

An acting player and durable mod attachment are available, but the December
host consumes the pending table and seed in its [vehicle unpack path](https://gitlab.com/horizon-rust/horizon/-/blob/11cd4438f756aa5ed1fb90802dfde0cf7a9e38be/crates/horizon-client/src/game/world/container_loot.rs#L66)
before invoking the fill callback. Hopper access, the cart's own tick and
[below-world disposal](https://gitlab.com/horizon-rust/horizon/-/blob/11cd4438f756aa5ed1fb90802dfde0cf7a9e38be/crates/horizon-client/src/game/entities/boats/below_world.rs#L20)
can do so without a player interaction. The callback can edit an already
rolled output list, not recover the original metadata and atomically claim
the holder before ordinary access. Compare upstream's
[private chest minecart](https://github.com/LootrMinecraft/Lootr/blob/fef3d548482ce08ba43fa9acaeaac71bc842e9ed/common/src/main/java/noobanidus/mods/lootr/common/entity/LootrChestMinecartEntity.java#L67-L85),
which overrides vanilla unpack entirely.

An SDK/host extension must make the pending table and signed seed available
for atomic transfer before any shared unpack, then keep that converted entity
out of vanilla menus, item automation, and destructive item spill. Declining
the handoff must leave both pending metadata and ordinary behavior unchanged.
