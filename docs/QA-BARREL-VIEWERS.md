# Disposable check for the Lootr barrel front

[Upstream Lootr](https://github.com/LootrMinecraft/Lootr/blob/fef3d548482ce08ba43fa9acaeaac71bc842e9ed/common/src/main/java/noobanidus/mods/lootr/common/block/entity/LootrBarrelBlockEntity.java#L45-L67) changes the barrel on the first open and last close. This fixture covers that state and the artwork, not the separate opening and closing sounds.

Use Horizon 26.3 at `11cd4438f756aa5ed1fb90802dfde0cf7a9e38be`. Install the same checked package on a dedicated server and two distinct clients. Use a fresh save and the deterministic [custom loot pack](../tests/fixtures/custom-loot-pack). Turn off conversion on chunk load for the fresh case so that the first use also exercises conversion.

Place an east-facing vanilla barrel with `LootTable:"lootr_qa:chests/sample"` and `LootTableSeed:-1234567890123L`. Place an ordinary barrel with one diamond nearby. Start with both players in Survival and no emeralds or diamonds.

| Step | Expected converted barrel state | Other checks |
| --- | --- | --- |
| First viewer opens | East, open | The second client can read the open state before making a claim. The first player takes exactly one emerald. |
| Second viewer opens | East, open | The first menu stays empty. The second owner's single emerald stays in that owner's claim. |
| First viewer closes | East, open | Leave the second menu open. Save a disposable snapshot with `save-all flush`. |
| Remaining viewer disconnects with menu open | East, closed | Rejoin under the same identity. The unopened ordinary barrel still holds its diamond. |
| Both worlds restart | East, closed | Check the normally stopped world and the snapshot saved open. Reopen the spent claim, attempt a withdrawal, and confirm it remains empty. |

Read `block X Y Z` using each client's control endpoint and cross-check it from the server with `execute if block`. Check the exact seed and both UUID-keyed claims with `data get block` and both player inventories with `data get entity`. The ordinary barrel must remain vanilla and shared, with exactly one diamond, and no loose loot should be present. Run again starting from a separate stopped disposable v0.4.4 save which already contains the two claims. The old barrel palette has a facing but no `open` property.

The state check does not prove rendered pixels. In a graphical client, aim both views at the front and side of the barrel. Before the second player opens it, both should see the open front but the side should still follow that viewer's own claim status. After the second player opens it, that player's side may switch to claimed. Confirm the chest and shulker models are unchanged. A headless result should record this graphical check as pending.

### Linux dedicated server and two headless clients

Follow the [prepared runtime and package instructions](QA-LINUX.md) and add
`--barrel-viewers`. Use `--native-sdk-dir` with the native source archives
or `--runtime-dir` with Wasm archives. Pass the candidate and the matching
v0.4.4 baseline to check the old facing-only palette as well as a fresh world.

The fixture asserts replicated occupancy on both clients and keeps the
private barrel open when the first viewer closes it. That player opens and
closes the ordinary barrel while the other's private window stays open.
Both clients must see each barrel's independent open state. The last
private viewer disconnects and the barrel must close. The fixture checks
closure after restart, the unchanged opaque holder token across occupancy
changes, signed seed, each owner's inventory and the ordinary diamond.

This inspects replicated block state, not rendered pixels. Use a graphical
client for the front and player-specific side comparison above.

### Flowberry Windows dedicated server

Use the [Windows fixture](QA-FLOWBERRY-WINDOWS.md) with `--barrel-viewers`,
both checked archives, and the prepared resources. Add `--native` for a
native source archive and omit it for a Wasm candidate.
Run the claim inspection fixture separately since both spend the second
player's stored stack. The Windows receipt reports the occupancy fixture
independently of any graphical comparison.

For the artwork check, use the same prepared resources and a checked
native package on a Windows runner with a working offscreen renderer.

```powershell
python tools/check_windows_barrel_render.py --candidate $candidate --resources $resources --output $newOutputDirectory
```

Two offscreen clients capture their own front and side views in the closed
and open states. A third loopback client holds the barrel open so the two
observers can compare the same state without claiming it during capture.
The output directory contains eight PNGs and a receipt with the host pin,
candidate checksum and frame checksums. These are offline loopback clients,
not authenticated integrated LAN players.

### Verified on Flowberry, 12 December 2026

- The [native run](https://github.com/allenplay7/lootr-horizon/actions/runs/48922490706)
  and [Wasm run](https://github.com/allenplay7/lootr-horizon/actions/runs/48923076644)
  passed full dedicated-server gameplay in fresh worlds and worlds upgraded
  from published native v0.4.4, including last-viewer disconnect, restart,
  isolated claims, ordinary barrel behavior, and no additional payout.
- In the [native Windows capture](https://github.com/allenplay7/lootr-horizon/actions/runs/48923354489),
  the center 60×60 pixel crops matched exactly on the open front for both
  viewers. Each viewer's own side was unchanged between open and closed.
  The two players' side views differed in about 6% of cropped pixels by
  more than 10 RGB levels in at least one channel in both states.
  [Captured frames and checksums](https://github.com/allenplay7/lootr-horizon/actions/runs/48923354489/artifacts/16594384818)
