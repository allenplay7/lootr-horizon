import unittest
from unittest.mock import patch

import check_operator_isolation as qa
from check_trapped_multiplayer import FILETIME_UNIX_EPOCH


class LanModel:
    """The pinned control reply shapes, without a real client or server."""

    world = "lootr-qa-operator-ci"
    owner = "c0000000-0000-0000-0000-000000000001"
    visitor = "d0000000-0000-0000-0000-000000000002"
    name = "FixtureOp"

    def __init__(self):
        self.joined = False
        self.visitor_pos = [40, 70, 40]
        self.visitor_uuid = "Guest has the following entity data: [I; -805306368, 0, 0, 2]"
        self.claim = [False, None]
        self.menu = [None, None]
        self.diamond = [True, True]
        self.inventory = [{qa.EMERALD: 1}, {}]
        self.events = [[], []]
        self.guest_commands = []
        self.permission_override = None
        self.silent_denial = False
        self.argument_denial = False
        self.wrong_context = False
        self.refill_on_reopen = False
        self.keep_guest_diamond = False
        self.lan_rows = [{"name": self.name, "placed": True}]
        self.level = 0
        self.level_changes = []
        self.guest_command_levels = []
        self.drops = []
        self.drop_on_click = False

    def client(self, player):
        return lambda *args: self.request(player, *args)

    def feedback(self, player, line):
        events = self.events[player]
        events.append({"event": "chat", "seq": len(events) + 1, "text": line})

    def request(self, player, op, *args):
        if op == "state":
            if player == 1 and not self.joined:
                return {"screen": "title", "world": None}
            position = self.visitor_pos if player else [2.5, 100, -1.5]
            return {"world": self.world, "screen": "playing", "gamemode": "survival",
                    "dimension": "minecraft:overworld", "player": {"position": position}}
        if op == "lan":
            assert not player
            if args[:2] == ("op", qa.GUEST):
                assert self.joined
                self.level = args[2]
                self.level_changes.append(self.level)
                return {"ok": True}
            assert args == ("status",)
            return {"host": self.name, "port": 57575, "open": True,
                    "guests": self.lan_rows + ([{"name": qa.GUEST, "placed": True}] if self.joined else [])}
        if op == "connect":
            assert player == 1 and args == ("127.0.0.1:57575", qa.GUEST)
            assert not self.joined
            self.joined = True
        elif op == "inventory":
            return {"counts": dict(self.inventory[player])}
        elif op == "entities":
            assert player == 0 and args == (7, "minecraft:item")
            return {"type": "minecraft:item", "entities": self.drops}
        elif op == "block":
            block = {qa.CLAIM: "lootr:lootr_chest", qa.VANILLA: "minecraft:chest"}[args]
            return {"loaded": True, "block": block}
        elif op == "events":
            events = self.events[player]
            rows = events[-1:] if args == ("--limit", 1) else events[args[1]:]
            return {"last": len(events), "events": rows}
        elif op == "command":
            line, = args
            if player == 1:
                self.guest_commands.append(line)
                self.guest_command_levels.append(self.level)
                if (self.permission_override and self.permission_override[0] in line
                    and (len(self.permission_override) == 2 or self.permission_override[2] == self.level)):
                    self.feedback(player, self.permission_override[1])
                elif self.argument_denial:
                    self.feedback(player, "Incorrect argument for command")
                    context = 'wire-mark' if self.wrong_context else line
                    self.feedback(player, context + '<--[HERE]')
                elif not self.silent_denial:
                    self.feedback(player, "Unknown or incomplete command. See below for error")
                return {"ok": True}
            if line == "data get entity @s UUID":
                self.feedback(0, "Owner has the following entity data: [I; -1073741824,0,0,1]")
            elif line == f"data get entity {qa.GUEST} UUID":
                self.feedback(0, self.visitor_uuid)
            elif line == f"tp {qa.GUEST} 2.5 100 1.5":
                self.visitor_pos = [2.5, 100, 1.5]
            elif line == "data get block 0 100 0 lootr_table_seed":
                self.feedback(0, f"0, 100, 0 has the following block data: {qa.SEED}L")
            else:
                prefix, action, x, y, z, uuid = line.split()
                assert (prefix, action, x, y, z) == ("lootr", "inspect-claim", "0", "100", "0")
                claim = {self.owner.replace("-", ""): self.claim[0],
                         self.visitor.replace("-", ""): self.claim[1]}[uuid.replace("-", "")]
                self.feedback(0, qa.PRESENT if claim is not None else qa.ABSENT)
        elif op == "interact":
            assert args in (qa.CLAIM, qa.VANILLA) and self.menu[player] is None
            self.menu[player] = args
            if args == qa.CLAIM and (self.claim[player] is None or self.refill_on_reopen):
                self.claim[player] = True
        elif op == "screen":
            if self.menu[player] is None:
                return {"screen": "playing", "slots": []}
            slots = [{"slot": slot, "item": None} for slot in range(300, 327)]
            if self.menu[player] == qa.CLAIM and self.claim[player]:
                slots[12].update(item=qa.EMERALD, count=1)
            if self.menu[player] == qa.VANILLA and self.diamond[player]:
                slots[0].update(item=qa.DIAMOND, count=1)
            return {"screen": "container", "slots": slots}
        elif op == "click-slot":
            assert args[1:] == ("shift",)
            if self.drop_on_click:
                self.drops = [{"item": {"item": qa.EMERALD, "count": 1}}]
            if self.menu[player] == qa.CLAIM and args[0] == 312 and self.claim[player]:
                self.claim[player] = False
                self.inventory[player][qa.EMERALD] = self.inventory[player].get(qa.EMERALD, 0) + 1
            if self.menu[player] == qa.VANILLA and args[0] == 300 and self.diamond[player]:
                self.diamond[player] = False
                if not self.keep_guest_diamond:
                    self.diamond[1 - player] = False
                self.inventory[player][qa.DIAMOND] = 1
        elif op == "close":
            self.menu[player] = None
        else:
            raise AssertionError((player, op, args))
        return {"ok": True}


class OperatorDriverTests(unittest.TestCase):
    def setUp(self):
        self.model = LanModel()
        original = qa.wait_for
        stub = patch.object(qa, "wait_for", lambda label, read, accepts:
                            original(label, read, accepts, timeout=0))
        stub.start()
        self.addCleanup(stub.stop)

    def run_case(self, previous=None):
        return qa.run_case(self.model.client(0), self.model.client(1), self.model.world, previous)

    def test_refuses_a_duplication_that_only_leaves_an_extra_ground_item(self):
        self.model.drop_on_click = True
        with self.assertRaisesRegex(qa.FixtureError, "Loose items remain"):
            self.run_case()
        self.assertEqual(self.model.inventory[0], {qa.EMERALD: 1, qa.DIAMOND: 1})
        self.assertEqual(self.model.inventory[1], {qa.EMERALD: 1})

    def test_windows_second_phase_requires_a_new_process_before_any_guest_connects(self):
        base = FILETIME_UNIX_EPOCH
        first = {"pid": 15, "created": base + 10}
        second = {"pid": 16, "created": base + 30}
        host, guest = self.model.client(0), self.model.client(1)
        args = (host, guest, self.model.world)
        with patch.object(qa.time, "time_ns", return_value=2000):
            initial = qa.record_run(*args, None, lambda: first, case=qa.run_case)
        self.model.joined = False
        with self.assertRaisesRegex(qa.FixtureError, "after the initial report"):
            qa.record_run(*args, initial, lambda: first, case=qa.run_case)
        self.assertFalse(self.model.joined)
        with patch.object(qa.time, "time_ns", return_value=4000):
            reopened = qa.record_run(*args, initial, lambda: second, case=qa.run_case)
        self.assertTrue(reopened["windows_host_restart_verified"])
        self.assertNotIn("host process restart confirmation", reopened["not_covered"])
        self.assertIn("package installation", reopened["not_covered"])

    def test_records_denials_then_shared_storage_and_both_depleted_claims_after_reopen(self):
        initial = self.run_case()
        self.assertEqual(initial["denials"], 8)
        self.assertEqual(initial["denial_levels"], [0, 1])
        self.assertEqual(self.model.level_changes, [0, 1, 0])
        self.assertEqual(self.model.guest_command_levels, [0] * 4 + [1] * 4)
        self.assertEqual(initial["owner"], self.model.owner)
        self.assertEqual(initial["visitor"], self.model.visitor)
        self.assertEqual(initial["emeralds"], [1, 1])
        self.assertEqual(initial["diamonds"], [1, 0])
        self.assertEqual(self.model.guest_commands,
                         [f"lootr inspect-claim 0 100 0 {self.model.owner}",
                          f"lootr reset-uuid 0 100 0 {self.model.owner}",
                          f"lootr reset-player 0 100 0 {self.model.name}",
                          "lootr reset-all 0 100 0"] * 2)
        self.model.joined = False
        reopened = self.run_case(previous=initial)
        self.assertEqual(reopened["phase"], "reopened")
        self.assertIn("host process restart confirmation", reopened["not_covered"])
        self.assertEqual(len(self.model.guest_commands), 8)

    def test_fails_if_guest_can_inspect_even_if_count_is_unchanged(self):
        self.model.permission_override = ("inspect-claim", qa.PRESENT)
        with self.assertRaisesRegex(qa.FixtureError, "Unexpected successful feedback for inspect-claim"):
            self.run_case()
        self.assertEqual(self.model.claim, [False, None])

    def test_stale_unknown_command_is_not_permission_evidence(self):
        self.model.feedback(1, "Unknown or incomplete command")
        self.model.silent_denial = True
        with self.assertRaisesRegex(qa.FixtureError, "Timed out waiting for inspect-claim permission refusal"):
            self.run_case()

    def test_contextual_argument_error_from_filtered_command_tree_is_denied(self):
        self.model.argument_denial = True
        self.assertEqual(self.run_case()['denials'], 8)

    def test_an_argument_error_for_a_different_command_does_not_prove_denial(self):
        self.model.argument_denial = True
        self.model.wrong_context = True
        with self.assertRaisesRegex(qa.FixtureError, "Timed out waiting for inspect-claim permission refusal"):
            self.run_case()

    def test_matching_but_stale_argument_error_context_does_not_prove_denial(self):
        line = f'lootr inspect-claim 0 100 0 {self.model.owner}'
        self.model.feedback(1, 'Incorrect argument for command')
        self.model.feedback(1, line + '<--[HERE]')
        self.model.silent_denial = True
        with self.assertRaisesRegex(qa.FixtureError, "Timed out waiting for inspect-claim permission refusal"):
            self.run_case()

    def test_refused_run_restores_guest_level_and_does_not_open_any_menu(self):
        self.model.permission_override = ("inspect-claim", qa.PRESENT, 1)
        with self.assertRaisesRegex(qa.FixtureError, "permission refusal at level 1"):
            self.run_case()
        self.assertEqual(self.model.level_changes, [0, 1, 0])
        self.assertEqual(self.model.level, 0)
        self.assertEqual(self.model.menu, [None, None])

    def test_rejects_a_different_guest_uuid_after_reopen(self):
        first = self.run_case()
        self.model.joined = False
        self.model.visitor_uuid = "Guest has the following entity data: [I; -805306368, 0, 0, 3]"
        with self.assertRaisesRegex(qa.FixtureError, "match the earlier phase"):
            self.run_case(previous=first)

    def test_refilled_claim_after_reopen_is_detected(self):
        first = self.run_case()
        self.model.joined = False
        self.model.refill_on_reopen = True
        with self.assertRaisesRegex(qa.FixtureError, "host's existing claim stays depleted"):
            self.run_case(previous=first)

    def test_detects_ordinary_chest_that_no_longer_shares_inventory(self):
        self.model.keep_guest_diamond = True
        with self.assertRaisesRegex(qa.FixtureError, "ordinary chest depleted for guest"):
            self.run_case()

    def test_wrong_world_is_refused_without_connecting_the_guest(self):
        with self.assertRaisesRegex(qa.FixtureError, "named disposable Survival world"):
            qa.run_case(self.model.client(0), self.model.client(1), "lootr-qa-operator-other")
        self.assertFalse(self.model.joined)

    def test_roster_without_local_host_row_still_works(self):
        self.model.lan_rows.clear()
        self.assertEqual(self.run_case()["denials"], 8)

    def test_other_guest_is_refused_before_connecting(self):
        self.model.lan_rows.append({"name": "OtherPlayer", "placed": True})
        with self.assertRaisesRegex(qa.FixtureError, "no guests"):
            self.run_case()
        self.assertFalse(self.model.joined)

    def test_malformed_or_ambiguous_roster_is_not_an_empty_lan(self):
        for row, message in (({"name": self.model.name}, "Ambiguous"),
                             ({"name": self.model.name.lower()}, "Ambiguous"),
                             ({"placed": True}, "Invalid")):
            with self.subTest(row=row):
                self.model.lan_rows = [{"name": self.model.name}, row]
                with self.assertRaisesRegex(qa.FixtureError, message):
                    self.run_case()
                self.assertFalse(self.model.joined)


if __name__ == "__main__":
    unittest.main()
