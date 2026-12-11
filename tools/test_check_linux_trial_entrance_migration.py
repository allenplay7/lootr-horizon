from collections import Counter
import json
from pathlib import Path
import tempfile
import unittest

import check_linux_trial_entrance_migration as trial


class TrialEntranceFixtureTests(unittest.TestCase):
    def test_stack_totals_count_each_slot_and_refuse_unreadable_items(self):
        snbt = ('Fixture has the following entity data: '
                '[{count: 2, Slot: 0b, id: "minecraft:stick"}, '
                '{count: 3, Slot: 1b, id: "minecraft:stick"}, '
                '{components: {"minecraft:damage": 37}, count: 1, Slot: 2b, '
                'id: "minecraft:diamond_pickaxe"}]')
        self.assertEqual(trial.all_stacks(snbt), {"minecraft:stick": 5, "minecraft:diamond_pickaxe": 1})
        self.assertEqual(trial.all_stacks("Fixture has the following entity data: []"), Counter())
        for stack in ('{count: 0, id: "minecraft:stick"}',
                      '{count: 3b, id: "minecraft:stick"}'):
            with self.assertRaisesRegex(RuntimeError, "(Invalid|Unreadable) stack"):
                trial.all_stacks(stack)

    def test_refuses_wrong_export_tag_table_or_offline_identity(self):
        manifest = {
            "disposable_fixture": True,
            "horizon_revision": trial.game.REV,
            "source": "Minecraft Java 1.21.1 with Lootr Fabric 1.11.38.127",
            "lootr_kind": "barrel",
            "dimension": "minecraft:overworld",
            "loot_table": trial.TABLE,
            "offline_names": list(trial.OFFLINE_NAMES),
            "owners": {"depleted": str(trial.offline_uuid(trial.DEPLETED)),
                       "pickaxe": str(trial.offline_uuid(trial.STOCKED))},
            "lootr_container": [0, -58, 0],
            "vanilla_chest": [1, -58, 0],
        }
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            path = root / "fixture.json"
            path.write_text(json.dumps(manifest))
            self.assertEqual(trial.read_fixture(root), manifest)
            for field, bad in (("disposable_fixture", False), ("loot_table", "minecraft:empty"),
                               ("owners", {}), ("lootr_container", [False, 0, 0])):
                path.write_text(json.dumps({**manifest, field: bad}))
                with self.subTest(field=field), self.assertRaises(RuntimeError):
                    trial.read_fixture(root)
