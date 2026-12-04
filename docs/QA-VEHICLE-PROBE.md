# Disposable vehicle API check

This standalone fixture investigates [#2](https://github.com/allenplay7/lootr-horizon/issues/2)
on the Horizon version in [the manifest](../horizon-mod.toml). It does not convert
vehicles, roll loot, replace vanilla menus, or provide personal vehicle inventories.
Do not include it in a Lootr release or install it in a save you intend to keep.

```powershell
python tools/vehicle_probe.py --cli C:\path\to\cargo-horizon-mod.exe
```

Install `dist/lootr_vehicle_probe.hmod` on a disposable authority launched with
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

A positive actor and persistence check would establish two prerequisites, not safe
conversion. Conversion still needs an authoritative handoff of the pending table
and seed before **any** shared unpack, including automation or removal, and
isolation from vanilla inventory and drop paths after the handoff. Ordinary
vehicles must keep vanilla behavior.
