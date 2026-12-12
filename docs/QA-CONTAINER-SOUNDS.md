# Public container sound fixture

This fixture targets Minecraft 26.3, Horizon revision
`11cd4438f756aa5ed1fb90802dfde0cf7a9e38be` and mod API 0.2.
Use only disposable worlds and two distinct test players. Install the checked
Lootr package on the dedicated authority and both clients. For the upgrade
case, install v0.4.4 first, take one owner's loot, close the world, replace the
package and restart that fixture. Do not use a real save.

## Expected behavior

Only the first live private viewer and last departing viewer produce a
public positional cue for a converted holder. A second open or first close
does not produce another one. The cue uses the vanilla block category and the
chest (also trapped chest), barrel, or shulker box sound event. It plays at
the holder, not at either player's location, and does not carry an owner,
claim status, or item data. Sound does not persist. A holder replaced at the
same location must not play its predecessor's delayed close cue.

Occupancy is sampled at the end of the authoritative level tick. An open
and close within a single sample interval is silent. Playback uses a fixed
midpoint pitch rather than upstream's randomized pitch. This does not add
chest or shulker lid animation, a private first-claim cue, or timer particles.

## Check in a temporary world

1. Use the [custom loot fixture pack](QA-CUSTOM-LOOT.md) and set
   `convert_on_chunk_load=false` in the current version so an unopened
   loot-table holder exercises first-use conversion. Place an ordinary
   stocked barrel at a different position as the shared-inventory control.
2. For each of the four eligible block types, position both players within
   hearing range. Have A open, then B open, then A close, then B close.
   Use separate ticks for each action. Each nearby client should receive
   exactly one open, zero on the second open and first close, and exactly
   one close on the final close. On the pinned Linux offline fixture the
   Horizon `tools/net_capture.py` proxy can compare the clientbound positional
   `sound` packets by sound event, block category and coordinate. A headless
   packet test does not establish audio output on a physical device.
3. For the custom-table barrel, have A take the single emerald before B's
   first open. Confirm A's claim is empty and B's was absent until B opened.
   Then confirm B's claim contains exactly one emerald, B's inventory has
   none, and A's inventory still has exactly one. No item entities should
   appear. Both players should receive the ordinary barrel's own sounds
   when it opens and closes, and its stocked diamond should be unchanged.
4. Stop the authority completely and restart the same test world.
   Confirm no converted-block sounds replay on login. Repeat first and
   last viewer checks at the barrel, then recheck both claims, A's emerald,
   the ordinary diamond, and the saved loot-table seed. Repeat the barrel
   checks after the stopped v0.4.4 fixture upgrade.

Rust unit coverage tests the edge transitions, overlap between distinct
holders, independent dimension unload, and sound-event selection. The SDK typed level sound takes the
remote broadcast path on the pinned host. The vanilla positional sound
command is issued on the authority's level tick, outside a guest's turn,
so it can target nearby remote players and the integrated local player
through the game's normal positional playback path.

## Replay positional sound checks on Linux

Follow the [headless runner setup](QA-LINUX.md), then add
`--sound-probe /path/to/pinned/horizon/source`. This uses the exact host
revision's capture tool on loopback and saves packets in the disposable
profiles. Use `--native-sdk-dir` with native archives or `--runtime-dir`
with Wasm archives. Pass the candidate and matching v0.4.4 baseline for
a separate stopped-save upgrade.

The runner checks first-open and last-close packets for chests, trapped
chests, barrels and shulkers for both nearby clients. It also checks ordinary
barrel cues, silence after a same-position barrel replacement, and no
playback from saved occupancy on restart. It moves one client out of barrel
sound range, then checks the nearby client still gets cues at the source
position and the distant client gets none at any position.

This is a packet receipt, not a physical audio or GUI test.

## Replay positional sound checks on Flowberry Windows

Follow the [Windows fixture](QA-FLOWBERRY-WINDOWS.md), adding
`--sound-probe <pinned-Horizon-source-directory>` to either package mode.
Use a checkout with unchanged line endings or stage `tools/net_capture.py`
and `crates/horizon-protocol/src/ids.rs` from the pinned Horizon source,
keeping their relative paths. Both hashes are checked before loading the
decoder. The fixture places the packet capture on
loopback around the disposable clients, and the result reports
`container_sound_receipts_checked` separately from visual occupancy.

To check the integrated host's local listener rather than a dedicated
server's remote packets, run this on Flowberry with a checked native package.

```powershell
python tools/check_windows_integrated_sound.py --candidate $candidate --resources $resources --output-dir $env:RUNNER_TEMP
```

The fixture launches a new offscreen developer single-player world. It checks
the real client's positional sound counters for one open and close on an
ordinary barrel and one on a converted barrel, then saves, stops the process,
and repeats after restart. It uses the game sound-event path with physical
audio disabled. It does not test authenticated LAN or speaker output.

### Verified on Flowberry, 12 December 2026

- [Native](https://github.com/allenplay7/lootr-horizon/actions/runs/48926091678)
  and [Wasm](https://github.com/allenplay7/lootr-horizon/actions/runs/48926576849)
  passed the four-family replay with two offline loopback clients in both fresh
  and published native v0.4.4-upgrade worlds. Both clients received exactly one
  sound for the first open and last close of each holder, with no middle cues.
  The ordinary diamond, private claims, and signed seeds survived process restart
  with no additional payout. An out-of-range client received no barrel cue.
- The [native integrated client](https://github.com/allenplay7/lootr-horizon/actions/runs/48926855173)
  recorded one open and close for the ordinary and the converted barrel, on
  both fresh launch and restart, with no replay on login.
