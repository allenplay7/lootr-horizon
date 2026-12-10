# Disposable item-frame API check

This test mod investigates [#13](https://github.com/allenplay7/lootr-horizon/issues/13)
on the Horizon revision in [the manifest](../horizon-mod.toml). It does not
convert item frames, store any loot, or present a different item to different
players. Do not use it with a save you intend to keep or include it in a release.

```powershell
python tools/frame_probe.py --cli C:\path\to\cargo-horizon-mod.exe
python tools/frame_template.py C:\Fixtures\LootrFrameStructure
```

The second command writes a real structure template with one stone support and
one south-facing, rotation-2 vanilla frame holding a single elytra. It creates a
new output directory and does not open or modify any save.

## Compare structure placement with an ordinary frame

1. Install `dist/lootr_frame_probe.hmod` on the authority for a disposable
   world. Copy the generated `generated` directory into that world while the
   authority is stopped. Launch with `--game-tests`. The probe only examines
   the documented test areas. Do not use personal worlds for this.
2. Prepare a safe floor around the following positions and place both frames.

   ```text
   /place template lootr_frame_probe:fixture 4 101 4 clockwise_90
   /setblock -4 101 4 minecraft:stone
   /summon minecraft:item_frame -5 101 4 {block_pos:[I;-5,101,4],Facing:4b,ItemRotation:2b,Item:{id:"minecraft:elytra",count:1}}
   ```

   The template uses actual structure entity placement. Its frame and support
   turn west with the template. This is an equivalent template fixture, not
   natural End City generation. The vanilla End City ship creates its elytra
   frame from a separate data marker rather than a saved template entity.
3. The authority log should show two `Frame probe join` lines with different
   positions but `disk=false face=4 rotation=2 item=elytra` on both. You know
   the origin because you ran the commands. The event gives position, type,
   dimension and disk-load status, but no origin. Do not classify a loaded
   frame from those fields, its appearance, or a nearby structure start.

## Verify actor attribution, persistence, and vanilla controls

1. Tag only the structure frame with `/tag <selector> add lootr_frame_probe`,
   after observing both joins. Choose the target by position and entity type.
   The independent ordinary frame must not carry that tag.
2. Connect a distinct remote TCP LAN guest. Use both empty-handed players to
   rotate the structure frame. Only the acting player should get the marker
   message, advancing `0 -> 1` on the host click and `1 -> 2` on the guest
   click. The frame must follow normal rotation, retain its shared elytra,
   and never grant an item from those clicks. Rotate the ordinary frame once
   as the guest and require no marker message. Neither player gets any loot.
3. Save and restart the authority. Both joins should report `disk=true`, and
   each frame should retain its own rotation and one elytra. Reconnect the
   same guest and click the marked frame. The actor-only marker should advance
   `2 -> 3` and the vanilla rotation should advance again.
4. Move both players out of pickup range, remove each support separately and
   verify exactly one normal frame item and one elytra drop per support. This
   is **shared vanilla** behavior, not a proof that private loot can drop or
   that a private frame can be protected by this probe.

A provenance or pre-add replacement API for both structure-template entities
and generation-marker spawns would unblock safe automatic conversion. The
production representation also needs to keep a source item out of the shared
visible and droppable slot, make delivery authoritative and once per owner,
and expose only an owner-scoped view. A durable marker by itself is insufficient.

## Observed on the pinned host

On the pinned Linux Horizon 26.3 authority (`0b14f8a`), the real template and
ordinary summon produced matching facing, rotation and single-elytra snapshots.
Their join events reported no source and only distinguished fresh joins from
loads after restart. A separate host and guest received their own marker replies.
After restarting, the marked frame's counter resumed and both frames retained
their vanilla item and rotation. Removing each support produced one shared
frame and one shared elytra, with no gains to either player. This verified the
ordinary controls and the equivalent template, not private delivery or a
naturally generated End City ship.

The pinned host [builds the End City ship frame from a data marker](https://github.com/Cha0sCollective/Horizon/blob/0b14f8acfd97fa2c750e42795249dcc981178ca4/crates/horizon-world/src/worldgen/structure/end_city.rs#L429-L463).
That separate path is why a template-entity-only extension would be insufficient.
Linux and Windows CI build and test the fixture and generate its template. They
do not install the probe or run the world. The installed Windows rerun is pending.

## Compare a naturally generated End ship and an ordinary frame

Use the pinned December Horizon 26.3 host
(`11cd4438f756aa5ed1fb90802dfde0cf7a9e38be`), a fresh **disposable** world
with seed 42 and structures enabled, and two separate clients. Install
the standalone frame probe on the server. For a Wasm fixture, build it
with `python tools/frame_probe.py --cli <pinned-cli> --wasm` and install
`dist/lootr_frame_probe-wasm.hmod`. The production Lootr package is separate.

1. Start the server with game tests enabled. Run these commands in the
   server console. Do not place a template or manually summon the ship's
   test frame. The positive control is natural structure generation.

   ```text
   execute in minecraft:the_end positioned 1200 85 1200 run locate structure minecraft:end_city
   execute in minecraft:the_end run forceload add 1888 608 2080 800
   execute in minecraft:the_end positioned 2078 93 713 run data get entity @e[type=minecraft:item_frame,distance=..2,limit=1,sort=nearest]
   lootr-frame-probe-report
   ```

   The locate result must be around `1984 ~ 704`. The resulting frame's
   anchor must be `2078 93 713`, west-facing at rotation 0 with exactly one
   elytra. The report must not overflow. Capture the join's disk flag and
   appearance independently of the vanilla data command. The report is
   console-only and refuses when game tests are disabled.
2. Place a separate stone support at `2094 117 713` and summon a normal
   frame at `2093 117 713` in the End with
   `{block_pos:[I;2093,117,713],Facing:4b,ItemRotation:0b,Item:{id:"minecraft:elytra",count:1}}`.
   Compare its join with the natural frame, then tag **only** the natural
   frame with `lootr_frame_probe`. From safe platforms west of each frame,
   rotate the natural frame with each client in turn and the control
   with one of them. Only the acting player should receive the counter
   for a tagged click. Neither click pathway pays the player any item.
3. Restart and compare both disk-load receipts, actual frame data and
   saved rotations. Reconnect the same second player, rotate the ship
   frame again and check that its counter resumes from 2. Then take both
   players out of range and remove the two supports separately. Each
   normal shared frame must drop one frame and one elytra.
4. Keep a separate already-converted Lootr holder and ordinary stocked
   barrel in the Overworld. Verify both existing personal claims, their
   signed seed and the ordinary stock through restart. The spent owner
   gets no repeat loot and the stocked owner gets exactly one item.

This diagnostic distinguishes known test inputs externally. It does
not infer provenance from any join flag or appearance, modify frame
contents, or implement private frame loot.

### December host result

On first admission of the **newly generated** seed-42 ship, the join
reported `disk=true`, west-facing, rotation 0, one elytra. The freshly
summoned control reported `disk=false` and the same appearance. The
disk flag is not proof of an entity's origin or even that its chunk was
previously saved. Horizon creates the ship frame from a structure
marker and admits it through the chunk entity loader. That loader
derives the flag from the absence of a runtime fresh-spawn marker.
[End ship marker source](https://gitlab.com/horizon-rust/horizon/-/blob/11cd4438f756aa5ed1fb90802dfde0cf7a9e38be/crates/horizon-world/src/worldgen/structure/end_city.rs#L429)
and [chunk entity admission](https://gitlab.com/horizon-rust/horizon/-/blob/11cd4438f756aa5ed1fb90802dfde0cf7a9e38be/crates/horizon-client/src/game/world/persist/loaded_pass.rs#L36).

The usable host extension must identify the structure piece or typed
generation marker before normal item-frame admission. A hook limited to
saved template entities would miss the natural ship. Adding only a
generic fresh flag would still not say which frames a mod can
safely replace.
