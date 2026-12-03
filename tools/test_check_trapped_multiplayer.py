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

    def client(self, player):
        return lambda *args: self.request(player, *args)

    def request(self, player, cmd, *args):
        if cmd == "state":
            if player == 1 and not self.joined:
                return {"world": None, "screen": "title"}
            return {"world": self.world, "screen": "playing", "gamemode": "survival",
                    "dimension": "minecraft:overworld", "player": {"position": [2.5, 100, 1.5]}}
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
            block = ("lootr:lootr_trapped_chest" if self.converted else "minecraft:trapped_chest")
            return {"loaded": True, "block": block if args == qa.TRAP else "minecraft:chest"}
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
            assert player == 0 and args == (f"tp {qa.GUEST} 2.5 100 1.5",)
        elif cmd == "interact":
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
        report = self.run_case(previous=prior)
        self.assertEqual(report["phase"], "reopened")
        self.assertIn("host process restart confirmation", report["not_covered"])
        self.model.joined = False
        self.model.loot[1] = True
        with self.assertRaisesRegex(qa.FixtureError, "guest's saved claim stays depleted"):
            self.run_case(previous=prior)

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
