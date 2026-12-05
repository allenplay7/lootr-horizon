import unittest

from check_barrel_upgrade import BARREL, CONTROL, DIAMOND, EMERALD, FixtureError, SEED, observe


class CheckBarrelUpgradeTests(unittest.TestCase):
    def setUp(self):
        self.world = "lootr-qa-barrel-fixture"
        self.phase = "guest-only"
        self.guest_name = "LootrGuest"
        self.opened = "true"
        self.host_screen = "playing"
        self.guest_address = "127.0.0.1:49999"
        self.guest_screen = "container"
        self.guest_claim = "{}"
        self.drops = []
        self.seed = SEED
        self.guest_inventory = {EMERALD: 1}

    def host(self, action, *args):
        owner = "LootrHost"
        state = {"world": self.world, "screen": self.host_screen}
        if action == "state":
            return state
        if action == "lan":
            rows = [{"name": owner}]
            if self.phase != "disconnected":
                rows.append({"name": self.guest_name})
            return {"open": True, "host": owner, "port": 49999, "guests": rows}
        if action == "inventory":
            return {"counts": {}}
        if action == "entities":
            return {"type": "minecraft:item", "entities": self.drops}
        if action == "block":
            return self.barrel(args)
        command, = args
        if command.startswith("data get entity "):
            value = "[I; -1, 2, 3, 4]" if command.endswith("@s UUID") else "[I; 0, 1, 2, 3]"
            return {"chat": [f"Player has the following entity data: {value}"]}
        label = "9, 150, 9 has the following block data: "
        if command.endswith("lootr_table_seed"):
            value = self.seed
        elif command.endswith("ffffffff000000020000000300000004"):
            value = f'{{0: {{id: "{EMERALD}", count: 1}}}}'
        elif command.endswith("00000000000000010000000200000003"):
            value = self.guest_claim
        elif command == "data get block 13 150 9 Items":
            label = "13, 150, 9 has the following block data: "
            value = f'[{{Slot: 3b, id: "{DIAMOND}", count: 1}}]'
        else:
            raise AssertionError(command)
        return {"chat": [label + value]}

    def guest(self, action, *args):
        if action == "state":
            return {"screen": self.guest_screen}
        if action == "status":
            return {"screen": "playing", "server": {"address": self.guest_address,
                    "name": self.guest_name, "loaded": True}}
        if action == "inventory":
            return {"counts": self.guest_inventory}
        if action == "block":
            return self.barrel(args)
        raise AssertionError(action)

    def barrel(self, position):
        if position == CONTROL:
            return {"loaded": True, "block": "minecraft:barrel"}
        self.assertEqual(position, BARREL)
        kind = "lootr:lootr_barrel"
        state = kind + "[facing=east"
        if self.phase != "released":
            state += ",open=" + self.opened
        return {"loaded": True, "block": kind, "state": state + "]"}

    def check(self):
        guest = None if self.phase == "disconnected" else self.guest
        return observe(self.host, guest, "lootr-qa-barrel-fixture", self.guest_name, self.phase)

    def test_guest_only_still_reports_open(self):
        report = self.check()
        self.assertEqual(report["guest_uuid"], "00000000000000010000000200000003")
        self.assertEqual(report["state"], "lootr:lootr_barrel[facing=east,open=true]")

    def test_released_and_restarted_checks_distinguish_absent_from_false(self):
        self.phase, self.guest_screen = "released", "playing"
        self.assertEqual(self.check()["state"], "lootr:lootr_barrel[facing=east]")
        self.phase, self.opened, self.guest_screen = "restarted", "false", "playing"
        self.assertEqual(self.check()["state"], "lootr:lootr_barrel[facing=east,open=false]")

    def test_wrong_world_stops_before_reading_any_nbt(self):
        self.world = "not-a-fixture"
        with self.assertRaisesRegex(FixtureError, "named disposable world"):
            self.check()

    def test_wrong_guest_endpoint_is_rejected(self):
        self.guest_address = "127.0.0.1:45555"
        with self.assertRaisesRegex(FixtureError, "loopback LAN"):
            self.check()

    def test_guest_claim_and_inventory_cannot_refill(self):
        self.guest_claim = f'{{0: {{id: "{EMERALD}", count: 1}}}}'
        with self.assertRaisesRegex(FixtureError, "refilled"):
            self.check()
        self.guest_inventory[EMERALD] = 2
        with self.assertRaisesRegex(FixtureError, "pickup count"):
            self.check()

    def test_wrong_open_state_seed_or_loose_item_cannot_pass(self):
        self.opened = "false"
        with self.assertRaisesRegex(FixtureError, "barrel state"):
            self.check()
        self.opened, self.seed = "true", "-2L"
        with self.assertRaisesRegex(FixtureError, "signed seed"):
            self.check()
        self.seed, self.drops = SEED, [{"item": {"item": EMERALD, "count": 1}}]
        with self.assertRaisesRegex(FixtureError, "loose items"):
            self.check()
