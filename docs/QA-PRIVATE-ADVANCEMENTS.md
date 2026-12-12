# Disposable-world check for private opening advancements

Use a new disposable world on the pinned Horizon host, two independent
player profiles and the deterministic custom loot table. Do not use
`/advancement grant` during the test.

1. Have both players open a shared diamond-stocked vanilla container.
   The diamond should remain shared. Neither player should have any
   `lootr:` criterion yet. Use operator preparation on the barrel and
   shulker without opening them. That must not earn any advancement.
2. Have one player open a private chest and barrel. Have the other open
   only a private trapped chest and shulker. Each should earn the root
   and only their own two container advancements. Inspect their separate
   advancement progress after stopping the host. No public advancement
   announcement or reward item is intended.
3. Have the first player withdraw their chest item and open the same
   chest again. The spent claim must stay empty. Restart the host and have
   both players reopen their own containers. Check the same advancement
   IDs and the original criterion timestamps after the restart, along
   with preserved private stock, no repeat payout, and the vanilla diamond.
4. On a separate disposable save upgraded from v0.4.4, check that reopening
   an old claim can earn the owner advancement without rolling a new claim.
5. In a separate disposable world, add the `minecraft.custom:lootr.looted`
   scoreboard objective. Give the first player enough new private barrels to
   reach exactly ten first claims. Leave every new claim stocked. The first
   player's score must reach 10 and award `lootr:10loot`; the second player's
   score and progress must not change. Stop the host, restart the same world,
   and check that both the score and advancement survived. Withdraw one saved
   claim, reopen it twice, and confirm the score remains 10 and exactly one
   item was paid out.

The supported criterion IDs are `lootr:chest_opened`,
`lootr:trapped_chest`, `lootr:barrel_opened` and
`lootr:shulker_opened`. They fire after the owner's private menu opens,
not on conversion, command preparation, or ordinary container use.
The server delivers the criterion at the end of the level tick, when
it can verify that the same window still belongs to the owner and holder.
The host stores and deduplicates progress through its advancement system.

Lootr also owns the saved custom statistic `lootr:looted`. It increases once
when a player creates a new private claim, not when they reopen a stocked or
spent claim. The shipped `lootr:score` criterion awards the upstream-compatible
10, 25, 50 and 100 container milestones. Saves upgraded from a release that did
not record this statistic start at zero; existing claims are not guessed or
retroactively counted. The 100-container advancement deliberately has no trophy
item reward because the upstream trophy block and item are not yet present in
this port.

Run the automated native and Wasm checks on the pinned Flowberry Windows runner
with `--looted-advancements`. The driver creates new disposable holders and
profiles, runs both a fresh world and a stopped prior-release upgrade, then
performs a full host-process restart. Its receipt records
`looted_advancements_checked: true`. It must never be pointed at a real save.
