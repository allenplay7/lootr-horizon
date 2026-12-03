import unittest
from unittest.mock import patch

import check_trapped_multiplayer as qa


class LanModel:
    """Protocol replies for driver tests. This deliberately isn't Horizon."""

    def __init__(self):
        self.world = "lootr-qa-trapped-ci"
        self.joined = self.converted = False
        self.server_handles_disconnect = True
        self.menus = [None, None]
        self.loot = [True, True]
        self.counts = [{}, {}]
        self.diamond = True
        self.power_override = None
        self.actions = []
        self.trap_missing = False
        self.seed_text = f"{qa.SEED}L"
        self.break_drops = {qa.TRAPPED_CHEST: 1}
        self.duplicate_during_pickup = False
        self.nearby_items = []
        self.extra_drop_after_break = False

    def client(self, player):
        return lambda *args: self.request(player, *args)

    def request(self, player, cmd, *args):
        if cmd == "state":
            if player == 1 and not self.joined:
                return {"world": None, "screen": "title"}
            return {"world": self.world, "screen": "playing", "gamemode": "survival",
                    "dimension": "minecraft:overworld", "player": {"position": [2.5, 100, 1.5 if player else -1.5]}}
        if cmd == "lan":
            return {"open": True, "port": 25565, "host": "FixtureHost",
                    "guests": [{"name": qa.GUEST, "placed": True}] if self.joined else []}
        if cmd == "block":
            if args == qa.WIRE:
                power = sum(menu == qa.TRAP for menu in self.menus)
                if self.power_override is not None:
                    power = self.power_override
                block = "minecraft:redstone_wire"
                return {"loaded": True, "block": block,
                        "state": f"{block}[east=side,power={power},west=none]"}
            block = "minecraft:air" if self.trap_missing else (qa.LOOTR_TRAP if self.converted else qa.TRAPPED_CHEST)
            return {"loaded": True, "block": block if args == qa.TRAP else "minecraft:chest"}
        if cmd == "entities":
            assert player == 0 and args == (7, "minecraft:item")
            return {"type": "minecraft:item", "entities": self.nearby_items}
        if cmd == "inventory":
            return {"counts": dict(self.counts[player])}
        if cmd == "screen":
            menu = self.menus[player]
            if menu is None:
                return {"slots": []}
            slots = [{"slot": i, "item": None} for i in range(300, 327)]
            if menu == qa.TRAP and self.loot[player]:
                slots[13].update(item=qa.EMERALD, count=1)
            if menu == qa.CHEST and self.diamond:
                slots[0].update(item=qa.DIAMOND, count=1)
            return {"slots": slots}

        self.actions.append((player, cmd, args))
        if cmd == "connect":
            assert player == 1 and not self.joined and args == ("127.0.0.1:25565", qa.GUEST)
            self.joined = True
        elif cmd == "command":
            assert player == 0
            line, = args
            if line == "data get block 0 100 0 lootr_table_seed":
                assert self.converted and not self.trap_missing
                return {"ok": True, "chat": [f"0, 100, 0 has the following block data: {self.seed_text}"]}
            if line.startswith("setblock "):
                assert line == ('setblock 0 100 0 minecraft:trapped_chest[facing=north]'
                                f'{{LootTable:"lootr_qa:chests/sample",LootTableSeed:{qa.SEED}L}}')
                assert self.trap_missing and self.menus == [None, None]
                self.converted = self.trap_missing = False
                self.loot = [True, True]
            else:
                assert line in (f"tp {qa.GUEST} 2.5 100 1.5", "tp @s 0.1250 100 -0.7500", "tp @s 2.5 100 -1.5")
                if line == "tp @s 0.1250 100 -0.7500":
                    self.counts[0][qa.TRAPPED_CHEST] = self.counts[0].get(qa.TRAPPED_CHEST, 0) + 1
                    self.nearby_items = []
                    if self.duplicate_during_pickup:
                        self.counts[1][qa.EMERALD] += 1
        elif cmd == "break":
            assert player == 0 and args == qa.TRAP and self.converted and not self.trap_missing
            assert self.menus == [None, None]
            self.trap_missing = True
            self.nearby_items = [{"item": {"item": qa.TRAPPED_CHEST, "count": 1}, "pos": [0.125, 100.1, -0.75]}]
            if self.extra_drop_after_break:
                self.nearby_items.append({"item": {"item": qa.EMERALD, "count": 1}, "pos": [0.5, 100.1, -0.5]})
            return {"ok": True, "pos": list(qa.TRAP), "block_before": qa.LOOTR_TRAP + "[facing=north]",
                    "block": "minecraft:air", "drops": self.break_drops}
        elif cmd == "interact":
            assert args != qa.TRAP or not self.trap_missing
            self.menus[player] = args
            self.converted |= args == qa.TRAP
        elif cmd == "click-slot":
            slot = int(args[0])
            assert args[1:] == ("shift",)
            if self.menus[player] == qa.TRAP and slot == 313 and self.loot[player]:
                self.loot[player] = False
                self.counts[player][qa.EMERALD] = 1
            if self.menus[player] == qa.CHEST and slot == 300 and self.diamond:
                self.diamond = False
                self.counts[player][qa.DIAMOND] = 1
        elif cmd == "close":
            self.menus[player] = None
        elif cmd == "disconnect":
            assert player == 1 and self.menus[player] == qa.TRAP
            self.joined = False
            if self.server_handles_disconnect:
                self.menus[player] = None
        else:
            raise AssertionError((player, cmd, args))
        return {"ok": True}


def no_retry(label, read, accept, timeout=12):
    if label == "exact trapped-chest pickup and no nearby drops":
        value = read()
        if accept(value):
            return value
    return WAIT_FOR(label, read, accept, timeout=0)


WAIT_FOR = qa.wait_for


class TestLanDriver(unittest.TestCase):
    def setUp(self):
        self.model = LanModel()
        stub = patch.object(qa, "wait_for", no_retry)
        stub.start()
        self.addCleanup(stub.stop)

    def run_case(self, world=None, previous=None):
        return qa.run_case(self.model.client(0), self.model.client(1), world or self.model.world, previous)

    def test_full_sequence_disconnects_guest_before_any_guest_close_input(self):
        result = self.run_case()
        self.assertEqual(result["power"], [0, 1, 2, 1, 0])
        self.assertEqual(result["emeralds"], [1, 1])
        self.assertEqual(result["diamonds"], [1, 0])
        self.assertEqual(result["seed"], qa.SEED)
        self.assertIn("host restart", result["not_covered"])
        actions = self.model.actions
        disconnect = next(i for i, step in enumerate(actions) if step[:2] == (1, "disconnect"))
        self.assertFalse(any(step[:2] == (1, "close") for step in actions[:disconnect]))
        self.assertEqual(self.model.counts, [{qa.EMERALD: 1, qa.DIAMOND: 1}, {qa.EMERALD: 1}])

    def test_refuses_a_different_world_before_connecting_or_clicking(self):
        with self.assertRaisesRegex(qa.FixtureError, "named disposable"):
            self.run_case("lootr-qa-trapped-other")
        self.assertEqual(self.model.actions, [])

    def test_reopened_world_checks_saved_empties_without_granting_more_loot(self):
        prior = self.run_case()
        self.model.joined = False
        self.model.loot[1] = True
        with self.assertRaisesRegex(qa.FixtureError, "guest's saved claim stays depleted"):
            self.run_case(previous=prior)
        self.model.joined = False
        self.model.loot[1] = False
        self.model.menus = [None, None]
        report = self.run_case(previous=prior)
        self.assertEqual(report["phase"], "reopened")
        self.assertIn("host process restart confirmation", report["not_covered"])
        self.assertEqual(report["seed"], qa.SEED)
        self.assertEqual(report["destruction_drops"], {
            "depleted_claims": {qa.TRAPPED_CHEST: 1}, "stocked_claims": {qa.TRAPPED_CHEST: 1},
        })
        self.assertEqual(self.model.loot, [True, True])  # The second chest was stocked, neither player took its loot.
        self.assertEqual(self.model.counts, [{qa.EMERALD: 1, qa.DIAMOND: 1, qa.TRAPPED_CHEST: 2}, {qa.EMERALD: 1}])

    def test_reopened_world_refuses_missing_or_inexact_seed_before_mining(self):
        prior = self.run_case()
        self.model.joined = False
        self.model.seed_text = f"{abs(qa.SEED)}L"
        with self.assertRaisesRegex(qa.FixtureError, "original signed Long seed"):
            self.run_case(previous=prior)
        self.assertFalse(any(step[1] == "break" for step in self.model.actions))

    def test_reopened_world_rejects_private_items_in_break_result(self):
        prior = self.run_case()
        self.model.joined = False
        self.model.break_drops = {qa.TRAPPED_CHEST: 1, qa.EMERALD: 2}
        with self.assertRaisesRegex(qa.FixtureError, "exactly one vanilla trapped chest"):
            self.run_case(previous=prior)

    def test_reopened_world_checks_guest_inventory_even_when_break_reports_expected_drop(self):
        prior = self.run_case()
        self.model.joined = False
        self.model.duplicate_during_pickup = True
        with self.assertRaisesRegex(qa.FixtureError, "Unexpected inventory change"):
            self.run_case(previous=prior)

    def test_reopened_world_checks_actual_ground_items_even_if_break_report_missed_one(self):
        prior = self.run_case()
        self.model.joined = False
        self.model.extra_drop_after_break = True
        with self.assertRaisesRegex(qa.FixtureError, "Unexpected ground items after mining"):
            self.run_case(previous=prior)

    def test_reopened_world_refuses_to_mine_with_unrelated_ground_items(self):
        prior = self.run_case()
        self.model.joined = False
        self.model.nearby_items = [{"id": 42, "kind": "item"}]
        with self.assertRaisesRegex(qa.FixtureError, "unrelated dropped items"):
            self.run_case(previous=prior)
        self.assertFalse(any(step[1] == "break" for step in self.model.actions))

    def test_reopened_world_refuses_unrelated_evidence_before_guest_connects(self):
        prior = self.run_case()
        self.model.joined = False
        self.model.actions.clear()
        prior["world"] = "lootr-qa-trapped-other"
        with self.assertRaisesRegex(qa.FixtureError, "does not match"):
            self.run_case(previous=prior)
        self.assertEqual(self.model.actions, [])

    def test_live_stale_redstone_after_disconnect_is_not_a_pass(self):
        self.model.server_handles_disconnect = False
        with self.assertRaisesRegex(qa.FixtureError, "power after guest disconnects"):
            self.run_case()

    def test_malformed_or_out_of_range_redstone_state_is_not_zero(self):
        for value in (16, -1, "unknown"):
            with self.subTest(value=value):
                self.model.power_override = value
                with self.assertRaisesRegex(qa.FixtureError, "Cannot read wire power"):
                    self.run_case()
                self.assertEqual(self.model.actions, [])


if __name__ == "__main__":
    unittest.main()
