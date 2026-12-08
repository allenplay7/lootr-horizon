import json
import os
from pathlib import Path
import socket
import sys
from tempfile import TemporaryDirectory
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
        self.restart_marker = None
        self.persist_marker = True
        self.events = []
        self.break_drops = {qa.TRAPPED_CHEST: 1}
        self.duplicate_during_pickup = False
        self.nearby_items = []
        self.extra_drop_after_break = False
        self.trap_recovered = False
        self.consume_recovered_on_place = True
        self.recovered_guest_leak = False
        self.local_lan_rows = [{"name": "FixtureHost", "placed": True}]
        self.guest_pos = [2.5, 100, 1.5]

    def client(self, player):
        return lambda *args: self.request(player, *args)

    def request(self, player, cmd, *args):
        if cmd == "state":
            if player == 1 and not self.joined:
                return {"world": None, "screen": "title"}
            return {"world": self.world, "screen": "playing", "gamemode": "survival",
                    "dimension": "minecraft:overworld",
                    "player": {"position": self.guest_pos if player else [2.5, 100, -1.5]}}
        if cmd == "lan":
            return {"open": True, "port": 25565, "host": "FixtureHost",
                    "guests": self.local_lan_rows + ([{"name": qa.GUEST, "placed": True}] if self.joined else [])}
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
        if cmd == "events":
            if args == ("--limit", 1):
                return {"last": len(self.events), "events": self.events[-1:]}
            assert args[0] == "--since", args
            return {"last": len(self.events), "events": self.events[args[1]:]}
        if cmd == "screen":
            menu = self.menus[player]
            if menu is None:
                return {"slots": []}
            slots = [{"slot": i, "item": None} for i in range(300, 327)]
            if menu == qa.TRAP and (
                (not self.trap_recovered and self.loot[player]) or
                (self.trap_recovered and player == 1 and self.recovered_guest_leak)
            ):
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
                self.events.append({"event": "chat", "seq": len(self.events) + 1,
                                    "text": f"0, 100, 0 has the following block data: {self.seed_text}"})
                return {"ok": True}
            modify_marker = f"data modify storage {qa.RESTART_STORAGE} marker set value "
            if line.startswith(modify_marker):
                assert self.converted and self.menus == [None, None]
                marker = json.loads(line.removeprefix(modify_marker))
                assert qa.RESTART_MARKER.fullmatch(marker)
                if self.persist_marker:
                    self.restart_marker = marker
                return {"ok": True}
            if line == f"data get storage {qa.RESTART_STORAGE} marker":
                value = json.dumps(self.restart_marker) if self.restart_marker else "no data"
                self.events.append({"event": "chat", "seq": len(self.events) + 1,
                                    "text": f"Storage {qa.RESTART_STORAGE} has the following contents: {value}"})
                return {"ok": True}
            if line.startswith("setblock "):
                assert line == ('setblock 0 100 0 minecraft:trapped_chest[facing=north]'
                                f'{{LootTable:"lootr_qa:chests/sample",LootTableSeed:{qa.SEED}L}}')
                assert self.trap_missing and self.menus == [None, None]
                self.converted = self.trap_missing = False
                self.loot = [True, True]
            elif line.startswith(f"tp {qa.GUEST} "):
                assert line in (f"tp {qa.GUEST} 2.5 100 1.5", f"tp {qa.GUEST} 6.5 100 3.5")
                self.guest_pos = list(map(float, line.split()[-3:]))
            else:
                assert line in ("tp @s 0.1250 100 -0.7500", "tp @s 2.5 100 -1.5")
                if line == "tp @s 0.1250 100 -0.7500":
                    self.counts[0][qa.TRAPPED_CHEST] = self.counts[0].get(qa.TRAPPED_CHEST, 0) + 1
                    self.nearby_items = []
                    if self.duplicate_during_pickup:
                        self.counts[1][qa.EMERALD] += 1
        elif cmd == "break":
            assert player == 0 and args == qa.TRAP and self.converted and not self.trap_missing
            assert self.menus == [None, None]
            assert self.guest_pos == [6.5, 100, 3.5]
            self.trap_missing = True
            self.nearby_items = [{"item": {"item": qa.TRAPPED_CHEST, "count": 1}, "pos": [0.125, 100.1, -0.75]}]
            if self.extra_drop_after_break:
                self.nearby_items.append({"item": {"item": qa.EMERALD, "count": 1}, "pos": [0.5, 100.1, -0.5]})
            return {"ok": True, "pos": list(qa.TRAP), "block_before": qa.LOOTR_TRAP + "[facing=north]",
                    "block": "minecraft:air", "drops": self.break_drops}
        elif cmd == "place":
            assert player == 0 and args == (*qa.TRAP, "--item", qa.TRAPPED_CHEST)
            assert self.trap_missing and self.menus == [None, None]
            self.trap_missing = self.converted = False
            self.trap_recovered = True
            inventory_change = {}
            if self.consume_recovered_on_place:
                self.counts[0][qa.TRAPPED_CHEST] -= 1
                inventory_change = {qa.TRAPPED_CHEST: -1}
            return {"ok": True, "changed": True, "inventory_change": inventory_change,
                    "block": {"block": qa.TRAPPED_CHEST}}
        elif cmd == "interact":
            assert args != qa.TRAP or not self.trap_missing
            self.menus[player] = args
            self.converted |= args == qa.TRAP and not self.trap_recovered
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


class WindowsRestartTests(unittest.TestCase):
    start = qa.FILETIME_UNIX_EPOCH + 15
    first = {"pid": 41, "created": start}
    second = {"pid": 41, "created": start + 30}
    previous = {"windows_host_process": first, "windows_host_observed": start + 5}

    def test_receipt_uses_process_birth_time_even_when_windows_reuses_pid(self):
        with (patch.object(qa, "run_case", return_value={
            "not_covered": ["host process restart confirmation", "package installation and checksum"],
        }), patch.object(qa.time, "time_ns", return_value=5000)):
            report = qa.record_run(None, None, "fixture", self.previous, lambda: self.second)
        self.assertEqual(report["windows_host_process"], self.second)
        self.assertEqual(report["windows_host_observed"], qa.FILETIME_UNIX_EPOCH + 50)
        self.assertTrue(report["windows_host_restart_verified"])
        self.assertEqual(report["not_covered"], ["package installation and checksum"])

    def test_same_preexisting_or_unproven_host_never_runs_destructive_fixture(self):
        old = {"pid": 55, "created": self.start + 2}
        for previous, process in ((self.previous, self.first), (self.previous, old), ({}, self.second)):
            with self.subTest(previous=previous, process=process), patch.object(qa, "run_case") as body:
                with self.assertRaises(qa.FixtureError):
                    qa.record_run(None, None, "fixture", previous, lambda: process)
                body.assert_not_called()

    def test_process_change_mid_fixture_refuses_to_record_success(self):
        with patch.object(qa, "run_case", return_value={}), self.assertRaisesRegex(
            qa.FixtureError, "changed during"
        ):
            qa.record_run(None, None, "fixture", None, iter([self.first, self.second]).__next__)

    def test_endpoint_port_is_validated_and_the_token_never_goes_to_powershell(self):
        with TemporaryDirectory() as work, patch.object(qa.subprocess, "run") as powershell:
            endpoint = Path(work) / "test.json"
            sentinel = "do-not-forward-endpoint-secret"
            endpoint.write_text(json.dumps({"transport": "tcp", "port": 42123, "token": sentinel}))
            powershell.return_value.stdout = json.dumps({**self.first, "name": "horizon-client"})
            self.assertEqual(qa.windows_host_process(endpoint), self.first)
            command = powershell.call_args.args[0][-1]
            self.assertIn("127.0.0.1", command)
            self.assertIn("42123", command)
            self.assertNotIn(sentinel, command)
            powershell.reset_mock()
            endpoint.write_text(json.dumps({"transport": "tcp", "port": "42123; throw 'bad'"}))
            with self.assertRaises(qa.FixtureError):
                qa.windows_host_process(endpoint)
            powershell.assert_not_called()

    @unittest.skipUnless(sys.platform == "win32", "Windows listener ownership")
    def test_windows_resolves_the_actual_owner_of_a_disposable_loopback_listener(self):
        with TemporaryDirectory() as work, socket.socket(socket.AF_INET, socket.SOCK_STREAM) as listener:
            listener.bind(("127.0.0.1", 0))
            listener.listen()
            endpoint = Path(work) / "test.json"
            endpoint.write_text(json.dumps({"transport": "tcp", "port": listener.getsockname()[1]}))
            with self.assertRaisesRegex(qa.FixtureError, "expected process"):
                qa.windows_host_process(endpoint)
            observed = qa.windows_host_process(endpoint, expected_process=Path(sys.executable).stem)
            self.assertEqual(observed["pid"], os.getpid())
            self.assertLessEqual(observed["created"], qa.FILETIME_UNIX_EPOCH + qa.time.time_ns() // 100)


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
        self.assertTrue(qa.RESTART_MARKER.fullmatch(result["fixture_marker"]))
        self.assertEqual(result["fixture_marker"], self.model.restart_marker)
        self.assertIn("host restart", result["not_covered"])
        actions = self.model.actions
        disconnect = next(i for i, step in enumerate(actions) if step[:2] == (1, "disconnect"))
        self.assertFalse(any(step[:2] == (1, "close") for step in actions[:disconnect]))
        self.assertEqual(self.model.counts, [{qa.EMERALD: 1, qa.DIAMOND: 1}, {qa.EMERALD: 1}])

    def test_refuses_a_different_world_before_connecting_or_clicking(self):
        with self.assertRaisesRegex(qa.FixtureError, "named disposable"):
            self.run_case("lootr-qa-trapped-other")
        self.assertEqual(self.model.actions, [])

    def test_accepts_the_roster_without_a_local_transport_row(self):
        self.model.local_lan_rows.clear()
        self.assertEqual(self.run_case()["power"], [0, 1, 2, 1, 0])

    def test_refuses_an_unrelated_lan_player_before_connecting(self):
        self.model.local_lan_rows.append({"name": "UnrelatedPlayer", "placed": True})
        with self.assertRaisesRegex(qa.FixtureError, "no other guests"):
            self.run_case()
        self.assertEqual(self.model.actions, [])

    def test_refuses_ambiguous_or_malformed_lan_rosters(self):
        for extra, error in (({"name": "fixturehost"}, "ambiguous local"),
                             ({"name": "FixtureHost"}, "ambiguous local"),
                             ({"placed": True}, "valid player names")):
            with self.subTest(extra=extra):
                self.model.local_lan_rows = [{"name": "FixtureHost"}, extra]
                with self.assertRaisesRegex(qa.FixtureError, error):
                    self.run_case()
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
        self.assertEqual(report["fixture_marker"], prior["fixture_marker"])
        self.assertEqual(report["destruction_drops"], {
            "depleted_claims": {qa.TRAPPED_CHEST: 1}, "stocked_claims": {qa.TRAPPED_CHEST: 1},
        })
        self.assertEqual(report["recovered_chest"], {
            "block": qa.TRAPPED_CHEST, "views_empty": ["host", "guest"], "host_chests_remaining": 1,
        })
        self.assertEqual(self.model.guest_pos, [2.5, 100, 1.5])
        self.assertEqual(self.model.loot, [True, True])  # The second chest was stocked, neither player took its loot.
        self.assertEqual(self.model.counts, [{qa.EMERALD: 1, qa.DIAMOND: 1, qa.TRAPPED_CHEST: 1}, {qa.EMERALD: 1}])

    def test_reopened_world_refuses_inexact_seed_even_with_previous_correct_feedback(self):
        prior = self.run_case()
        self.model.joined = False
        self.assertTrue(self.model.events[0]["text"].endswith(f"{qa.SEED}L"))
        self.model.seed_text = f"{abs(qa.SEED)}L"
        with self.assertRaisesRegex(qa.FixtureError, "original signed Long seed"):
            self.run_case(previous=prior)
        self.assertFalse(any(step[1] == "break" for step in self.model.actions))

    def test_reopened_world_requires_placement_to_consume_the_item(self):
        prior = self.run_case()
        self.model.joined = False
        self.model.consume_recovered_on_place = False
        with self.assertRaisesRegex(qa.FixtureError, "must consume one item"):
            self.run_case(previous=prior)

    def test_reopened_world_rejects_a_private_stack_in_the_recovered_guest_view(self):
        prior = self.run_case()
        self.model.joined = False
        self.model.recovered_guest_leak = True
        with self.assertRaisesRegex(qa.FixtureError, "recovered chest opens empty for the guest"):
            self.run_case(previous=prior)

    def test_reopened_world_refuses_preexisting_trapped_chest_items(self):
        prior = self.run_case()
        self.model.joined = False
        self.model.counts[0][qa.TRAPPED_CHEST] = 1
        with self.assertRaisesRegex(qa.FixtureError, "pre-existing trapped chest items"):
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

    def test_restart_refuses_a_matching_world_without_the_original_saved_marker(self):
        prior = self.run_case()
        self.model.joined = False
        self.model.actions.clear()
        # Keep the same world name, players, signed seed, blocks and item
        # counts. Only the first phase's saved marker is absent or different.
        self.model.restart_marker = "lootr-" + "c" * 32
        self.assertIn(prior["fixture_marker"], self.model.events[-1]["text"])
        with self.assertRaisesRegex(qa.FixtureError, "original saved fixture marker"):
            self.run_case(previous=prior)
        self.assertFalse(any(step[1] in ("connect", "break", "place") for step in self.model.actions))
        self.assertEqual(self.model.restart_marker, "lootr-" + "c" * 32)

    def test_initial_receipt_requires_the_marker_to_read_back(self):
        self.model.persist_marker = False
        with self.assertRaisesRegex(qa.FixtureError, "original saved fixture marker"):
            self.run_case()

    def test_restart_rejects_initial_evidence_without_a_valid_marker(self):
        prior = self.run_case()
        self.model.joined = False
        self.model.actions.clear()
        prior["fixture_marker"] = 'invalid" marker'
        with self.assertRaisesRegex(qa.FixtureError, "valid fixture marker"):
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
