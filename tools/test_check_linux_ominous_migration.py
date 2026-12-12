from pathlib import Path
import tempfile
import unittest

from check_linux_ominous_migration import AMPLIFIER, BOTTLE, PREFIX, migrated_stack, verify_bottles


class OminousFixtureTests(unittest.TestCase):
    def test_uses_one_exact_offline_stack_receipt(self):
        with tempfile.TemporaryDirectory() as directory:
            log = Path(directory) / "datafix.log"
            row = f"{PREFIX}{BOTTLE},3,3\n"
            for bad in ("", row + row, row.replace(",3,3", ",3,4")):
                log.write_text(bad)
                with self.assertRaisesRegex(RuntimeError, "offline migrated-bottle receipt"):
                    migrated_stack(log)
            log.write_text("source=3955 destination=5023 resource_tables=true\n" + row)
            self.assertEqual(migrated_stack(log), (BOTTLE, 3, 3))

    def test_live_count_does_not_accept_a_prefix_or_two_stacks(self):
        stack = f'{{components: {{"{AMPLIFIER}": 3}}, count: 3, id: "{BOTTLE}"}}'
        verify_bottles(stack, 3, 3)
        for bad in (stack.replace("count: 3", "count: 30"), stack + stack):
            with self.assertRaisesRegex(RuntimeError, "stack changed"):
                verify_bottles(bad, 3, 3)
