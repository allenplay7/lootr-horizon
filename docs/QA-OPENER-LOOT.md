# Disposable-world check for loot-table opener context

In a disposable world on the pinned Horizon build, copy [the fixture data pack](../tests/fixtures/opener-loot-pack) to that world's `datapacks` directory. Confirm it is enabled with `/datapack list enabled`.

1. Place an untouched chest with `{LootTable:"lootr_qa:chests/opener"}`. Open it with a diamond in the main hand. The only personal item should be an emerald.
2. Close, clear the main hand and reopen as the same player. The saved claim should still contain an emerald. Save and stop.
3. Set `loot_table_blacklist = lootr_qa:chests/opener` in Lootr's config. Restart and open the converted chest with a second player whose main hand is empty. The second player should receive only a gold ingot. A newly placed vanilla chest with the same loot table should remain vanilla after opening.
4. Restart and open the converted chest as the first player again with an empty main hand. The emerald should remain in that player's personal inventory, unaffected by the second player's roll.

This fixture exercises the opener's entity predicate, not container seeding or loot-context luck.
