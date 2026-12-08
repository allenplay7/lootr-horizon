# Check the conversion handoff after a block write

Repeat the [two-player literal-name fixture](QA-CUSTOM-LOOT.md#verify-containers-with-unportable-metadata-stay-vanilla) through both first open
and operator preparation on separate pending blocks. Verify that the
uncontested placements retain the signed seeds, that preparation alone
does not roll loot, that the guest's withdrawn claim stays depleted after
restart, and that the ordinary diamond is still shared.

For the interrupted-placement control, use only a disposable instrumented
host. Inject the fixtures at the boundary between the successful block
write and Lootr's next read. A command run later in the same world does not
exercise this timing.

- After the initial write, change the target to a stocked ordinary barrel.
  The barrel and its contents are authoritative. Lootr must neither add its
  saved table or title nor restore the old chest over it.
- Keep the intended Lootr state but seed a different table and an existing
  claim into the new holder before the same read. Their exact values must
  survive. Lootr must not reuse them to open the pending conversion.
- Before the first write returns, replace the new Lootr block with another
  block and then place an empty Lootr block in the exact same state. Record
  all three committed changes at the target. The final factory-empty holder
  must not receive the old table or produce a claim, even though a snapshot of
  that holder alone looks like a successful conversion. Changes to a
  neighboring coordinate must not make the uncontested control fail.
- Refuse initialization with the intended untouched holder present. On the
  recovery write, supply a stocked vanilla holder or another block before
  the restore read. Lootr must not replace that holder's data with the old
  pending table. As the clean control, let a refused initialization restore
  a fresh instance of the exact previous vanilla state and kind. Only this
  instance should receive the original saved data. Repeat a refused
  initialization with a changed-and-restored recovery write. If the final
  vanilla holder is empty and matches the old facing, it still must not
  receive the detached table or name when the intermediate write was heard.

Save and restart after each control. Check exact NBT, both players' items,
and the separate ordinary chest. No private claim or loose item should be
created by a refused handoff. This is not atomic rollback. If a host update
supersedes a write, Lootr leaves the authoritative result alone, even when
that means it cannot restore the old detached pending data. The pinned
[host write](https://github.com/Cha0sCollective/Horizon/blob/0b14f8acfd97fa2c750e42795249dcc981178ca4/crates/horizon-client/src/game/native_hooks/shared.rs#L2022-L2037)
processes level events before returning. It does not return a committed
block-entity identity. The candidate can distinguish an observed state
replacement through the server's `block_changed` callback. A same-state
block-entity replacement with identical empty metadata and **no** block
state notification remains indistinguishable at this boundary. A
host-owned compare-and-replace transaction would also need to install the
new metadata before callbacks can observe or alter the placement.
