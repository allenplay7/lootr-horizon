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

The supported criterion IDs are `lootr:chest_opened`,
`lootr:trapped_chest`, `lootr:barrel_opened` and
`lootr:shulker_opened`. They fire after the owner's private menu opens,
not on conversion, command preparation, or ordinary container use.
The server delivers the criterion at the end of the level tick, when
it can verify that the same window still belongs to the owner and holder.
The host stores and deduplicates progress through its advancement system.
