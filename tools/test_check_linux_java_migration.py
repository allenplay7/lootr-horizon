from collections import Counter
import json
from pathlib import Path
import tempfile
import unittest
from unittest import mock

import check_linux_java_migration as migration


class JavaMigrationFixtureTests(unittest.TestCase):
    def test_disposable_export_preflight_checks_output_separation_and_manifest(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            source, output = root / "generated", root / "output"
            (source / "test-world").mkdir(parents=True)
            output.mkdir()
            (source / "test-world/level.dat").write_bytes(b"sample")
            with self.assertRaisesRegex(RuntimeError, "outside the retained export"):
                migration.checked_export(source, source / "test-world")
            with self.assertRaisesRegex(RuntimeError, "must contain fixture.json"):
                migration.checked_export(source, output)
            manifest = source / "fixture.json"
            manifest.write_text('{}')
            with self.assertRaisesRegex(RuntimeError, "unedited disposable"):
                migration.checked_export(source, output)
            before = migration.fingerprint(source)
            manifest.write_text('{"edited": true}')
            self.assertNotEqual(before, migration.fingerprint(source))

    def test_disposable_export_preflight_rejects_reparse_links(self):
        with tempfile.TemporaryDirectory() as folder:
            source = Path(folder)
            child = source / "test-world"
            child.mkdir()
            with mock.patch.object(Path, "is_junction", new=lambda path: path == child):
                with self.assertRaisesRegex(RuntimeError, "contains a link"):
                    migration.fingerprint(source)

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

    def test_end_city_gear_requires_exact_visibility_enchantments_and_trim(self):
        # Isolate the most complex profile to make failures in the SNBT assertions terse.
        with mock.patch.object(migration, "END_CITY_GEAR", (
            ("chestplate", 517, 229, ("protection", 4), ("unbreaking", 3)),
        )):
            diamond = ('{components: {"minecraft:trim": {pattern: "minecraft:ward", material: "minecraft:diamond"}, '
                       '"minecraft:tooltip_display": {hidden_components: ["minecraft:trim", "minecraft:enchantments"]}, '
                       '"minecraft:damage": 517, "minecraft:enchantments": {"minecraft:unbreaking": 3, '
                       '"minecraft:protection": 4}}, count: 1, Slot: 9b, id: "minecraft:diamond_chestplate"}')
            iron = ('{components: {"minecraft:damage": 229, '
                    '"minecraft:enchantments": {"minecraft:protection": 4, "minecraft:unbreaking": 3}, '
                    '"minecraft:trim": {material: "minecraft:emerald", pattern: "minecraft:silence"}}, '
                    'count: 1, id: "minecraft:iron_chestplate"}')
            migration.check_end_city_gear(f"[{diamond}, {iron}]", trimmed=True)
            migration.check_end_city_gear(
                f'[{diamond.replace("hidden_components:", "hide_tooltip: 0b, hidden_components:")}, {iron}]',
                trimmed=True)
            for before, after in (("517", "516"), ("ward", "spire"),
                                  ('"minecraft:unbreaking": 3', '"minecraft:unbreaking": 2'),
                                  ('"minecraft:trim", ', ""), ("hidden_components:", "hide_tooltip: 1b, hidden_components:")):
                with self.subTest(after=after), self.assertRaisesRegex(RuntimeError, "diamond_chestplate changed"):
                    migration.check_end_city_gear(f"[{diamond.replace(before, after)}, {iron}]", trimmed=True)
            with self.assertRaisesRegex(RuntimeError, "diamond_chestplate changed"):
                migration.check_end_city_gear(f"[{diamond}, {iron}]", trimmed=False)

    def test_private_menu_checks_occupied_holder_slots_without_player_slots(self):
        outside = {"slot": 8, "stack": {"item": "minecraft:diamond", "count": 5}}
        inside = {"slot": 300, "stack": {"item": "minecraft:iron_sword", "count": 1}}
        menu = {"screen": "inventory", "carried": None, "slots": [outside]}
        self.assertTrue(migration.private_menu_matches(menu, Counter()))
        menu["slots"].append(inside)
        self.assertFalse(migration.private_menu_matches(menu, Counter()))
        stocked = Counter({"minecraft:iron_sword": 1})
        self.assertTrue(migration.private_menu_matches(menu, stocked))
        self.assertFalse(migration.private_menu_matches(
            {**menu, "slots": [outside, inside, inside]}, Counter({"minecraft:iron_sword": 2})))
        self.assertFalse(migration.private_menu_matches({**menu, "screen": "other"}, stocked))
        self.assertFalse(migration.private_menu_matches({**menu, "carried": inside["stack"]}, stocked))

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
            for table in (migration.TRIAL_INTERSECTION_CHEST, migration.JUNGLE_TEMPLE):
                for kind in ("chest", "barrel"):
                    selected = {**manifest, "loot_table": table, "lootr_kind": kind}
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
            end_city = {**manifest, "loot_table": migration.END_CITY, "dimension": migration.END,
                        "armor_trims": True}
            path.write_text(json.dumps(end_city))
            self.assertEqual(migration.read_fixture(root), end_city)
            for wrong in ({"dimension": migration.OVERWORLD}, {"dimension": migration.NETHER},
                          {"lootr_kind": "chest"}, {"armor_trims": 1}, {"armor_trims": None}):
                path.write_text(json.dumps({**end_city, **wrong}))
                with self.subTest(wrong=wrong), self.assertRaisesRegex(RuntimeError, "unedited disposable"):
                    migration.read_fixture(root)
            for field, bad in (("disposable_fixture", False), ("loot_table", "minecraft:empty"),
                               ("owners", {}), ("lootr_container", [False, 0, 0])):
                path.write_text(json.dumps({**manifest, field: bad}))
                with self.subTest(field=field), self.assertRaises(RuntimeError):
                    migration.read_fixture(root)
