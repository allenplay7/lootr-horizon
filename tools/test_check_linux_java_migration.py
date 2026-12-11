from collections import Counter
import json
from pathlib import Path
import tempfile
import unittest

import check_linux_java_migration as migration


class JavaMigrationFixtureTests(unittest.TestCase):
    def test_stack_totals_count_each_slot_and_refuse_unreadable_items(self):
        snbt = ('Fixture has the following entity data: '
                '[{count: 2, Slot: 0b, id: "minecraft:stick"}, '
                '{count: 3, Slot: 1b, id: "minecraft:stick"}, '
                '{components: {"minecraft:damage": 37}, count: 1, Slot: 2b, '
                'id: "minecraft:diamond_pickaxe"}]')
        self.assertEqual(migration.all_stacks(snbt), {"minecraft:stick": 5, "minecraft:diamond_pickaxe": 1})
        self.assertEqual(migration.all_stacks("Fixture has the following entity data: []"), Counter())
        for stack in ('{count: 0, id: "minecraft:stick"}',
                      '{count: 3b, id: "minecraft:stick"}'):
            with self.assertRaisesRegex(RuntimeError, "(Invalid|Unreadable) stack"):
                migration.all_stacks(stack)

    def test_water_buckets_must_remain_separate_stacks(self):
        self.assertEqual(migration.all_stacks('[{count: 1, id: "minecraft:water_bucket"}]'),
                         {migration.WATER_BUCKET: 1})
        with self.assertRaisesRegex(RuntimeError, "Stacked minecraft:water_bucket"):
            migration.all_stacks('[{count: 3, id: "minecraft:water_bucket"}]')

    def test_multiple_cakes_must_stay_unstacked(self):
        one = '{count: 1, id: "minecraft:cake"}'
        self.assertEqual(migration.all_stacks(f'[{", ".join([one] * 4)}]'), {migration.CAKE: 4})
        with self.assertRaisesRegex(RuntimeError, "Stacked minecraft:cake"):
            migration.all_stacks('[{count: 4, id: "minecraft:cake"}]')
    def test_intersection_axe_keeps_exact_visible_components(self):
        snbt = ('{components: {"minecraft:enchantments": {"minecraft:sharpness": 5}, '
                '"minecraft:damage": 1000}, count: 1, id: "minecraft:diamond_axe"}')
        migration.check_intersection_axe(snbt)
        migration.check_intersection_axe(snbt.replace('id:', 'Slot: 4b, id:'))
        for before, after in (("1000", "1001"), ("sharpness", "smite"), ("axe", "hoe"),
                              ('5},', '5, "minecraft:unbreaking": 1},'),
                              ('1000}', '1000, "minecraft:repair_cost": 1}')):
            with self.subTest(after=after), self.assertRaisesRegex(RuntimeError, "diamond_axe changed"):
                migration.check_intersection_axe(snbt.replace(before, after))

    def test_mansion_chainmail_keeps_exact_trim_damage_and_protection(self):
        snbt = ('{components: {"minecraft:trim": {pattern: "minecraft:vex", material: "minecraft:copper"}, '
                '"minecraft:damage": 97, "minecraft:enchantments": {"minecraft:protection": 4}}, '
                'count: 1, Slot: 3b, id: "minecraft:chainmail_chestplate"}')
        migration.check_mansion_mail(snbt)
        for before, after in (("97", "98"), ("vex", "coast"), ("copper", "gold"),
                              ("protection", "fire_protection"), ("chainmail", "iron")):
            with self.subTest(after=after), self.assertRaisesRegex(RuntimeError, "chainmail_chestplate changed"):
                migration.check_mansion_mail(snbt.replace(before, after))

    def test_refuses_wrong_export_tag_table_or_offline_identity(self):
        manifest = {
            "disposable_fixture": True,
            "horizon_revision": migration.game.REV,
            "source": "Minecraft Java 1.21.1 with Lootr Fabric 1.11.38.127",
            "lootr_kind": "barrel",
            "dimension": "minecraft:overworld",
            "loot_table": migration.TRIAL_ENTRANCE,
            "offline_names": list(migration.OFFLINE_NAMES),
            "owners": {"depleted": str(migration.offline_uuid(migration.DEPLETED)),
                       "pickaxe": str(migration.offline_uuid(migration.STOCKED))},
            "lootr_container": [0, -58, 0],
            "vanilla_chest": [1, -58, 0],
        }
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            path = root / "fixture.json"
            for table in (migration.TRIAL_ENTRANCE, migration.TRIAL_INTERSECTION_BARREL,
                          migration.VILLAGE_FISHER, migration.VILLAGE_SNOWY_HOUSE,
                          migration.VILLAGE_SHEPHERD,
                          migration.VILLAGE_MASON, migration.VILLAGE_BUTCHER,
                          migration.WOODLAND_MANSION):
                valid = {**manifest, "loot_table": table}
                path.write_text(json.dumps(valid))
                self.assertEqual(migration.read_fixture(root), valid)
            for kind in ("chest", "barrel"):
                selected = {**manifest, "loot_table": migration.TRIAL_INTERSECTION_CHEST,
                            "lootr_kind": kind}
                path.write_text(json.dumps(selected))
                if kind == "chest":
                    self.assertEqual(migration.read_fixture(root), selected)
                else:
                    with self.assertRaisesRegex(RuntimeError, "unedited disposable"):
                        migration.read_fixture(root)
            for table in (migration.BASTION_TREASURE, migration.BASTION_STABLE):
                nether = {**manifest, "loot_table": table, "dimension": migration.NETHER}
                path.write_text(json.dumps(nether))
                self.assertEqual(migration.read_fixture(root), nether)
                path.write_text(json.dumps({**nether, "dimension": migration.OVERWORLD}))
                with self.assertRaisesRegex(RuntimeError, "unedited disposable"):
                    migration.read_fixture(root)
            for field, bad in (("disposable_fixture", False), ("loot_table", "minecraft:empty"),
                               ("owners", {}), ("lootr_container", [False, 0, 0])):
                path.write_text(json.dumps({**manifest, field: bad}))
                with self.subTest(field=field), self.assertRaises(RuntimeError):
                    migration.read_fixture(root)
