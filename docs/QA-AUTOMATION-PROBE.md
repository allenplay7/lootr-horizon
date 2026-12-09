# Third-party storage probe

The probe is a separate test mod. It does not register or change Lootr blocks,
read claims, commit item moves, or ship in the Lootr release. Use it only with an
isolated Horizon 26.3 fixture at the revision in [the manifest](../horizon-mod.toml).

```powershell
python tools/storage_probe.py --cli C:\path\to\cargo-horizon-mod.exe
```

Install `dist/lootr_storage_probe.hmod` on the fixture server along with the
candidate Lootr package. For a fixture host that runs WebAssembly, add
`--wasm` to the same build command and install
`dist/lootr_storage_probe-wasm.hmod` instead. Install only one probe variant
per instance. Give the observer operator level 2. Use
`/lootr-storage-probe <pos>` on each target. It reports pass or fail, never
the item types, UUIDs, or inventory contents.

- For a converted block, the internal SDK slot read must report zero declared
  slots. The external `ITEMS` lookup must be absent or zero-slot on every face
  and unsided. The bulk `STORAGE` lookup must be absent or return a terminal
  empty page.
- The positive control is a **single ordinary vanilla chest without a pending
  loot table**, containing one plain diamond and nothing else. It must expose 27
  slots and report that exact diamond through both public capability paths.
  A different item, altered component patch, inconsistent slot quantity, or
  incomplete bulk page is not a control pass. This
  prevents an unavailable backend from looking like successful isolation.

### Observe attempted moves and rollback

Launch the disposable fixture with `--game-tests` to enable the separate
level-2 `/lootr-storage-rollback <pos>` command. The ordinary storage and
packet read probes do not require that option. Do not enable this write
probe in a world you intend to keep.

1. Run it on the single ordinary chest with one plain diamond and no pending
   loot table. For both `ITEMS` and `STORAGE` on every face and unsided, the
   probe must see one item extracted or inserted **inside** an aborted
   transaction and exactly the original quantity after the abort. It tests
   extraction and insertion in separate transactions. A handler that
   only reports success without moving anything does not pass.
2. Run it while each Lootr type contains a full one-emerald claim for A and
   a depleted claim for B. Where there is an exported handler, the probe
   attempts to extract an emerald and insert a diamond. Every write must
   move zero items, and the ordinary read-only checks must still pass
   afterward. An absent handler is accepted only on Lootr, not on the
   ordinary control.
3. Recheck the actual owners' menus and item counts. No owner should have
   a diamond in their claim, A's emerald must still be there, and B's claim
   must stay empty. Repeat after saving and restarting the disposable host.
   Also check that a non-operator is denied, and that even an operator is
   denied if the host is restarted without game-test mode.

The fixture trusts the pinned SDK's transaction rollback for public item
storage. It is not a way to run arbitrary third-party handlers on real saves.

## Disposable multiplayer check

1. Use the [one-emerald pack](../tests/fixtures/custom-loot-pack) and make a
   converted chest, trapped chest, barrel, and shulker. Probe the ordinary
   control as well as each converted target. For the latter, keep player A's
   full claim, player B's depleted claim, and a never-opened owner distinct.
2. Probe after conversion, after the first take, and after save and restart.
   Probe while a private menu is open and closed. After each set of probes,
   verify that the control still contains its diamond, A and B can access
   only their own items, and opening a depleted claim does not create new loot.
3. Place extraction and insertion hoppers at the converted chest using known
   controls. Verify no extraction from the private claim and no insertion into
   it. Check the comparable ordinary chest still accepts ordinary automation.
4. As a non-operator, try the server command and confirm that it returns
   no probe output. Break a disposable converted chest after its checks and
   confirm it drops no private loot. Record the mod, probe and host revisions.

## Scope

This tests the public item-consumer contract, including the Horizon bulk
adapter over sided slots. It is not a sandbox for trusted server mods that
can call the raw block-entity NBT API. Java Create, Jade, and Sherds are not
Horizon capability consumers and are not exercised by this probe.

## Guest block-entity synchronization

Install the same probe on the host and on the **remote guest**. The probe
listens to accepted block-entity tags after decoding. It stores flags and
the fixture positions and handles, never tags, private items, or UUIDs. It does not
capture menu traffic, custom appearance payloads, wire bytes, or malformed
packets dropped by the host. Older Lootr sends an empty tag. With the
per-viewer appearance feature, the only permitted nonempty tag is exactly
`lootr_look_token` as a positive NBT Long. This is an opaque holder identity,
not a claim state. An extra key, a wrong type, or a nonpositive value fails
on either observed route. A golden control block proves both routes are
active instead of assuming silence means isolation.

1. In a disposable world, the host places
   `/setblock <pos> lootr_storage_probe:sync_control` beside the Lootr target,
   in the **same chunk**. Convert the target **before** the guest loads that
   chunk. Use a remote TCP guest, not the host window or a local splitscreen
   player. Start the guest well outside the chunk in the same dimension.
   Run `/lootr-packet-probe arm <control-x> <control-y> <control-z> <target-x> <target-y> <target-z>`
   using absolute integer coordinates, then approach until both blocks render.
   The guest's `/lootr-packet-probe report` is initially inconclusive.
2. While the guest can see both blocks, the host runs
   `/lootr-packet-pulse <control-pos>`. It queues a sync of the control's
   fixed, harmless marker. A pass needs the specific control's canary in
   the chunk and update routes, the target's block entity present at the
   end of that same chunk load, and both entities still present at report.
   Tags at other positions or in another dimension cannot satisfy this check.
   On builds with appearance enabled, require the report to say
   `opaque target chunk token observed` for an already initialized holder.
   A pass with `no target chunk token observed` still checks the allowlist but
   does not positively exercise the token on the target's chunk route.
   If the report remains inconclusive, fix the fixture setup before drawing
   any privacy conclusion.
3. With the guest still watching, the host creates a claim and takes
   its item. The guest's report must not flip to failure. Repeat with a
   guest claim and separate inventories. Record that result, have the
   guest unload the chunk, and arm it again before revisiting and pulsing the
   control to inspect the saved-claim load route. Probe server storage and
   count item totals using the steps above.
4. Save and restart before both players reopen existing claims. Repeat
   from step 1's out-of-range position and arm command, then compare the report
   and item counts. Use screenshots or plain pass/fail results, not NBT
   dumps. A pass covers accepted block-entity sync tags for this fixture,
   not all network packet types or every third-party integration. Repeat for
   each Lootr block type. Disconnecting or explicitly resetting the probe
   clears any previous evidence.

## Per-viewer appearance receipts

Use two distinct TCP clients on a disposable offline-mode Horizon 26.3 server
bound to loopback. The pinned host's `client_packet` hook does not see negotiated
mod payloads, which are consumed by the raw dispatcher before that hook. The
separate test relay observes just `lootr:appearance_v1` on the exact installed
packages. It binds and connects only to IPv4 loopback and forwards the original
bytes without changes. It writes one summary per connection, never a capture,
holder token, UUID, or item. Use the shared-tag check above independently.

Create the same control and single Lootr holder in one fixture chunk. Before
starting the relays, let A claim the holder and withdraw its loot without B
opening the holder. Leave both players outside the chunk and disconnect them.
From the repository, compile the standalone decoder:

```powershell
rustc +1.99.1 --edition 2024 tests/fixtures/appearance_receipt.rs -o C:\Fixtures\appearance-receipt.exe
```

Run the following in two terminals, one relay per client. Use different
`--listen-port` and `--report` values for the second. Change the server port
and target coordinates to match the disposable fixture.

```powershell
python tools/appearance_wire_probe.py --server-port 25565 --listen-port 25566 --target 137 100 4 --decoder C:\Fixtures\appearance-receipt.exe --report C:\Fixtures\appearance-a.txt
```

1. Connect each client to its own relay and approach from opposite sides.
   A must report a target snapshot and B must report `appearance empty only`.
   `INCONCLUSIVE` is not a pass. If B also saw the target, an empty snapshot
   arriving later cannot hide it.
2. Let B open their own claim. Both latest snapshots must now contain the
   target. Verify the ordinary storage control, withdraw independently and
   check that depleted claims still receive a target snapshot.
3. Save and fully stop the server, then restart it with the same fixture.
   Start fresh relays with fresh reports, rejoin outside the chunk, and
   check that both still receive the target. Verify that reopening does not
   duplicate items, then reset A's claim. A must receive an empty snapshot
   while B must still report `appearance target only` for this connection.

An unexpected scoped row, a second row, extra bytes or a paginated frame fails
the one-holder fixture. Unrelated well-headed snapshots do not count. This
is not a validator for large paginated snapshots, rendered artwork, or
unrelated channels. Use the relay only for this local offline test, not for a
real save, an authenticated server, or an Internet-facing connection.

## Verified scope

The installed disposable Linux LAN fixture on Horizon 26.3 at `0b14f8a`
passed against the published v0.4.3 download and again against an unpublished
stacked gameplay candidate. Both actual players retained their own claim
contents after restart. The guest took four emeralds in total across the four
container types and did not recover any by reopening spent claims. The
ordinary one-diamond chest remained usable by hoppers. Both accepted control
tag routes were observed and no nonempty target tags were accepted. These are
positive and negative controls for this fixture, not a general guarantee about
private menu packets, raw server NBT, or third-party mods.

Linux and Windows CI exercise the standalone probe's Rust checks and the
WebAssembly source target. They do not install Horizon or run a world. The
installed Windows multiplayer and restart run remains outstanding.
