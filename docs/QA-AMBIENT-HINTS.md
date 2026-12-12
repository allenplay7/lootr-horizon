# Verify private nearby hints

These optional visuals target Horizon revision `11cd4438f756aa5ed1fb90802dfde0cf7a9e38be`,
Minecraft 26.3 and mod API 0.2. They do not change the contents, identifiers or
timers saved by Lootr. Do not run this fixture on a real save.

Set `ambient_unopened_particles = true` in the server's `lootr-server.conf` to
show a pulse to a viewer without a saved claim at that holder. Set
`ambient_timer_particles = true` to show pending, enabled refresh and decay
hints. Both options default to false. A spent claim still counts as a claim.
If an opener's saved record is ambiguous or unreadable, it does not qualify
as either unopened or a refresh candidate. Decay is a holder-wide timer and
can be shown to both nearby viewers. The earliest qualifying timer wins and
decay wins a tie. A malformed present generation suppresses the refresh
hint without rewriting the generation, deadline or claims. An absent
legacy generation is valid.

A matching Horizon client can mute any cue in its `lootr-client.conf` using
`unopened_particles = false`, `refresh_particles = false` or
`decay_particles = false`. This only controls local rendering. Clients that
decline the optional channels still play without the cues. They are not sent
a fallback broadcast. Each cue contains only the dimension and holder position.
There is no player ID, loot, time or shared block-entity tag in the cue.
Spectators and players outside eight blocks do not receive it. The client
drops a delayed cue when the local block is no longer an eligible kind.

## Disposable two-client check

1. Start with the [single-emerald fixture table](../tests/fixtures/custom-loot-pack)
   and disable automatic chunk conversion. Keep a stocked ordinary barrel in
   the same room. Prepare a pending fixture barrel with `lootr prepare`.
   Stand two different players within eight blocks. With unopened hints enabled,
   both should get the cue without any claim being created.
2. Have A take their one emerald and close the barrel. Leave B without a claim.
   Enable refresh and decay timers, set `refresh_all=false` and
   `decay_all=false` with empty timer filter lists, and explicitly `lootr schedule-refresh` for the
   test barrel. A should receive a refresh hint, B an unopened hint. Repeat
   with A farther than eight blocks or in Spectator and check that A no longer
   receives cues while B still sees their own unopened hint.
3. For a synthetic corruption check, run `data merge block <pos>
   {lootr_generation:"fixture-invalid"}` while the deadline is well in the
   future. A should no longer get refresh hints, and B's unopened cue
   should continue. Allow at least two 80-tick sampling cycles. Have B
   open without taking their emerald. Save and stop the server, restart the
   same world, and check that neither owner receives refresh hints for
   the unreadable generation.
4. Repair only that value with `data merge block <pos> {lootr_generation:42L}`.
   Both owners should get the refresh hint. The deadline and signed table
   seed should remain exactly as saved. Schedule an earlier future decay and
   verify that both viewers then get decay instead. Check an ordinary barrel
   never sends a Lootr cue. Verify the spent claim does not pay again and the
   stocked owner can take their single emerald once. The ordinary diamond and
   the absence of loose items must still hold. Repeat with a stopped
   v0.4.4 fixture save. Watch the server close and restart as separate processes.
5. For rendered verification, mute one cue on one client and confirm it can
   still see other cue types. A headless check can use the pinned Horizon
   decoder to read play-state custom payloads on separate connections. Packet
   delivery does not verify client rendering.

The implementation staggers candidates over four groups and processes only
loaded holders, with a bounded candidate set per viewer. Rust tests cover
private and malformed claims, saved generation, timer selection, payload
shape, client preferences and the independent per-viewer budgets.

## Replay the packet checks without Windows

Set up the [pinned Linux smoke runner](QA-LINUX.md). Reuse its resources,
Rust library and candidate/baseline arguments with
`tools/check_linux_ambient.py` instead of `tools/check_linux_gameplay.py`.
Use `--native-sdk-dir` with the native source archives or `--runtime-dir`
with Wasm archives.
Add `--capture-source /path/to/pinned/horizon/source` for the upstream
loopback capture script. The runner rejects a different or locally edited
capture script and creates new test worlds and player profiles.

The replay verifies distinct private cues for the spent and unclaimed
viewers, silence outside the radius and in Spectator, and suppression of
refresh when the saved generation is malformed. An out-of-range viewer
stands beside an ordinary barrel that must emit no hint and must keep its
diamond through restart. It restarts with the
malformed value still in the save, repairs only that value, and checks
refresh and earlier-decay precedence. Every cue must contain exactly the
fixture coordinates and dimension. Neither the saved deadline nor either
player's one-item payout may change, and the ordinary barrel must keep its
diamond across both process restarts. With the v0.4.4 baseline argument the
same checks also run after a stopped-save upgrade. Read `result.json` for
the successful cases, package mode and exact hashes.

This is packet receipt on offline loopback. For the Windows graphical replay,
use `tools/check_windows_gameplay.py --ambient-probe <source-directory>` with
the normal checked candidate and stopped-save baseline. The decoder files
must match the pinned Horizon source. Two offscreen clients compare their
local particle counters with the dedicated server's packets. After a restart,
one client mutes only refresh and must still get decay. The scenario writes
only inside its new temporary world and profiles.

### Windows verification, 12 December 2026

Replay against the pinned Horizon Nightly using the
[native](https://github.com/allenplay7/lootr-horizon/actions/runs/48931099772)
and [Wasm](https://github.com/allenplay7/lootr-horizon/actions/runs/48931445917)
receipts. The scenarios use two real offscreen clients, with a separate fresh
world and a stopped save created using published native v0.4.4. With different
claims at the same holder, the clients create different local particles.
After a restart, A receives refresh but creates no refresh particle, B
still creates one, and both create decay. The receipt compares actual
particle-engine counts, not screenshots or physical display output.

The packet and save checks also cover Spectator, out-of-range silence,
unreadable saved generations, restart and repair, timer precedence,
unchanged ordinary storage, and exact one-item payouts without duplication.
This is offline loopback, not authenticated integrated LAN.
