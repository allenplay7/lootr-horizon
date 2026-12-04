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

This fixture does not implement private loot. A brush implementation needs
an authoritative pre-stroke or custom brushable path with the player, face,
hand and progress before unpack and replacement. A pot implementation needs
a typed pending snapshot and a way to atomically replace it without unpacking
or spilling the original. The shared completion callback and ordinary hopper
insertion do not provide either handoff.
