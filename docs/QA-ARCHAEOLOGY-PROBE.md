# Disposable archaeology and decorated-pot API check

This standalone test mod investigates [#3](https://github.com/allenplay7/lootr-horizon/issues/3)
on the revision in [the manifest](../horizon-mod.toml). It does not convert
blocks, insert items, or change drops. Do not install it in a save you intend
to keep or include it in the Lootr release.

```powershell
python tools/archaeology_probe.py --cli C:\path\to\cargo-horizon-mod.exe
```

Install `dist/lootr_archaeology_probe.hmod` in a disposable instance with the
[one-emerald table](../tests/fixtures/custom-loot-pack). Launch the authority
with `--game-tests` and connect a distinct TCP LAN guest. Build a solid floor
at Y=99. The operator command `/lootr-archaeology-probe <pos>` reads only a
loaded Y=100 block in the Overworld with X and Z in 0–15. It reports whether
the block has a modeled entity and its public `ITEMS` slot counts for no side,
up and down. It does not read or print any stored item, table, or player ID.
A level-zero guest must be refused.

## Shared brush progress and completion

1. Place suspicious sand and gravel at `0 100 0` and `4 100 0`, each with
   `{LootTable:"lootr_qa:chests/sample",LootTableSeed:-1234567890123L}`.
   Run the probe on both. A nearby ordinary single chest is the slot-count
   control. Check the pending tags without rolling them using `/data get block`.
2. As the host in Survival, brush the sand only until the first dusted stage.
   The guest should see that same block state. The original table/seed fields
   should be gone and the block should hold one already rolled shared emerald.
   The gravel is still pending. Neither player should get an emerald yet.
3. Stop and restart the host. Rejoin using the same guest. The shared rolled
   emerald must still be stored and the sand must not regenerate the table.
   Let the guest complete it and the host complete the gravel. Each block
   turns into its ordinary base block and produces exactly one shared emerald.
   Keep the other player out of the active player's aim. Brushing the new
   ordinary base block should not produce additional loot.
4. Compare the one `Archaeology probe completion` log per brushable target.
   It reports whether the original block, brush, actor, and exact emerald
   matched. It sees the completed drop list before replacement, not the
   earlier stroke, progress update or table unpack. It never changes drops.

## Decorated pots and ordinary automation

1. Place a pending loot-table pot at `8 100 0` with the same table and seed
   and several known `sherds`, oriented west. The pinned save uses a compound,
   for example `sherds:{back:{id:"minecraft:angler_pottery_sherd"}}`, not a list.
   Place an ordinary empty pot
   at `12 100 0`. The probe should show `entity=false` and
   `ITEMS=absent/absent/absent` for both. The chest control should show a modeled
   entity and 27 slots on all three routes. Independently check the pot's
   signed seed, table and sherds with the vanilla data command.
2. Put a downward hopper and one diamond above each pot. The ordinary pot
   should receive its one diamond, and its hopper should empty. The pending
   pot must not receive one from its hopper, and its pending data must stay
   unchanged. Repeat the checks after restart.
3. Try a nonmatching diamond on the pending pot in Survival. The ordinary
   item-use route rolls the table to one shared emerald and keeps the diamond
   with the player. The sherds remain unchanged, and the SDK probe still does
   not find a modeled block entity. Remove the rolled pot and confirm it
   spills one emerald. The separate ordinary pot keeps its one diamond.
4. Place a fresh pending pot without a hopper at `8 100 4`. Verify the
   table and seed with `/data get block`, without using or brushing it. Keep
   the other player out of pickup range and break the pot directly. Collect
   and count the emerald separately from the rolled-and-broken control in
   step 3. The fresh pot must roll and drop exactly one shared emerald under
   vanilla removal. Removing or reopening the same position again must not
   add an emerald. The ordinary pot remains a separate one-diamond control.

## Observed on the pinned host

On native Linux Horizon 26.3 at `0b14f8a`, the guest saw the host's first
dusted stage. One rolled emerald survived a process restart in the block,
and the finishing callbacks matched each actor before vanilla replaced the
block. Ordinary sand yielded nothing on a subsequent brush attempt. Neither
pending nor ordinary pots exposed modeled block entities or public slots,
but the ordinary pot accepted the hopper's diamond and kept it across the
restart. The two pending pot cases (use then remove, and direct removal)
each yielded one shared emerald. These are vanilla and diagnostic checks,
not private loot delivery. Hosted Linux and Windows CI check the standalone
probe only. The installed Windows world rerun is still pending.

## What needs to change

The [pinned brush path](https://github.com/Cha0sCollective/Horizon/blob/0b14f8acfd97fa2c750e42795249dcc981178ca4/crates/horizon-client/src/game/blocks/brush.rs#L145-L264)
stores progress by block position, unpacks before incrementing, and exposes
the final drop list only when the block is about to be replaced. A private
brush implementation needs an authoritative pre-stroke or custom brushable
path with player, face, hand and progress, with control of shared unpack and
replacement so subsequent players can still finish independently.

Horizon [stores the pot outside generic entity and storage discovery](https://github.com/Cha0sCollective/Horizon/blob/0b14f8acfd97fa2c750e42795249dcc981178ca4/crates/horizon-client/src/game/blocks/machines/mod.rs#L405-L425).
The [saved-pot removal path](https://github.com/Cha0sCollective/Horizon/blob/0b14f8acfd97fa2c750e42795249dcc981178ca4/crates/horizon-client/src/game/blocks/spill.rs#L1056-L1078)
can skip its drop side effects, but skipping drops alone does not expose or
preserve the original table, seed, and sherds. A private pot needs a typed
pending snapshot and an atomic way to consume that snapshot into private
state without unpacking or spilling it. Ordinary pots must retain their
normal hopper and destruction behavior. [Upstream's private pot interaction paths](https://github.com/LootrMinecraft/Lootr/blob/fef3d548482ce08ba43fa9acaeaac71bc842e9ed/common/src/main/java/noobanidus/mods/lootr/common/block/LootrDecoratedPotBlock.java#L48-L112)
include attack, use, and player-owned projectiles.
