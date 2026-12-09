# Targeted resets of saved private claims

On a fresh disposable Horizon 26.3 world using the exact pin in
[`horizon-mod.toml`](../horizon-mod.toml), install the candidate and load
the [one-emerald data pack](../tests/fixtures/custom-loot-pack). Use
two separate clients with distinct fixture identities and a level-2
operator or the server console. Never run the synthetic NBT edits on
a world you intend to keep.

1. Set up a seeded temporary barrel with
   `{LootTable:"lootr_qa:chests/sample",LootTableSeed:-771L}` and an ordinary
   chest holding one diamond. Both players open the barrel. A leaves their
   claim stocked and B takes their one emerald.
2. Record both saved claims, the original seed, and the refresh and decay
   deadlines. Choose distant future deadlines so automatic refresh or decay
   cannot interfere. As the operator, add a synthetic string in slot key
   `"27"` of B's spent claim. That slot is outside the 27-slot menu.
3. Run both `/lootr reset-player <barrel-pos> <B>` and
   `/lootr reset-uuid <barrel-pos> <B-uuid>`. Each must refuse with a generic
   message and leave both saved claims, both deadlines and both menus alone.
   B must not get another emerald. A level-0 user must not be able to reset
   either player's claim.
4. Save and stop the host process completely. Restart the same disposable
   world and repeat both reset forms before editing the synthetic slot.
   Remove only that test slot and verify B's original claim is still spent.
   A can take their original emerald. A deliberate reset of B's now-readable
   claim must close only B's menu and grant one refill on the next open.
5. Stop and restart once more. Spent claims remain spent and repeat inputs
   pay nothing. Only the ordinary chest can supply its shared diamond and
   it can do so only once across both clients. Check for no loose items.
   The signed seed and deadlines must still match.

The Rust checks also cover noncanonical slot spellings, invalid or
missing stack fields, unregistered items, and ambiguous spellings of one
owner key. This guard applies only to the two targeted reset commands.
Other claim readers and bulk/timed reset behavior are tracked separately.
