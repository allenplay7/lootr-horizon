# Combined trapped chest, operator, and progression fixture

Use two distinct player UUIDs, the Horizon revision in [the manifest](../horizon-mod.toml), and
the same installed candidate on both Windows clients. Use only new disposable worlds or copies
of disposable saves. Record the candidate source revision and package SHA-256. The individual
[trapped chest](QA-TRAPPED-MULTIPLAYER.md), [operator](QA-CLAIM-INSPECTION.md), and
[progression](QA-PRIVATE-ADVANCEMENTS.md) checks still apply.

## Fresh world

1. Enable the [one-emerald fixture pack](../tests/fixtures/custom-loot-pack), set
   `refresh_ticks = 1200` and `decay_ticks = 0` in the disposable installation, and start the
   host. Place a pending vanilla trapped chest with the pack's `lootr_qa:chests/sample` table
   and signed seed `-1234567890123L`, dust next to it, and an ordinary barrel holding one
   diamond. Both players should be in Survival with empty inventories.
2. As the operator, run `/lootr prepare <pos>`, then `/lootr status <pos>`. The container
   has zero claims, no active deadline, empty shared storage, and the same signed seed. Dust
   stays at zero and neither player receives a sound or an advancement.
3. Track each player's `minecraft.custom:lootr.looted_stat` score. A opens first, then B.
   Dust must go to one then two. Only the first viewer produces an open sound for both nearby
   players. Each player's first open gives them one credit and the trapped chest advancement,
   never their partner's. B takes their one emerald while A leaves theirs untouched.
4. While both menus are open, use the host's `horizon-ctl command` to run
   `lootr reset-player <pos> <B>` as the operator without closing their menu to type.
   Only B's menu closes and only B's claim is cleared. Dust falls to one without a close
   sound. B reopens to one emerald and leaves it in the menu. Dust returns to two without
   another open sound or advancement credit.
5. Run `/lootr schedule-refresh <pos>` while both viewers are open. At the reported tick
   both menus close, dust falls to zero, and both nearby players hear exactly one close
   sound. Neither old claim survives, nothing drops on the ground, and player inventories
   still hold zero emeralds for A and one for B. Both players reopen and take one from their
   new claims. Verify exactly one for A and two for B and still one advancement credit each.
6. Close both menus. Save, exit the host, and restart. Reconnect the same players. The spent
   menus stay empty, credits and the signed seed persist, and the ordinary barrel still
   holds exactly one diamond. To isolate persistence from the next scheduled refresh,
   disable refresh while the host is stopped and verify the saved deadline still exists.
   Separately run the trapped chest destruction and re-placement fixture for exact drops.

## Upgrade from v0.4.3

Prepare a disposable v0.4.3 world with one stocked host claim, one spent guest claim, and a
separate ordinary barrel or chest with one diamond. Exit v0.4.3, copy the fixture, then install
the candidate and load only the copy. Before creating anything new, verify the signed seed,
old claims, and exact player and ordinary inventories. Old claims may earn their one-time
container type advancement on reopen but must add zero credit to the distinct-open statistic.
Then prepare a separate pending barrel with the command, confirm no claim exists, and open it
as the host. Only the host gains one credit and the barrel advancement. Save, restart and
reconnect both players to verify those old and new inventories, the advancement and credit,
and absence of extra items again.
