import unittest

from check_pinned_upgrade import timer_evidence
from java_save_fixture import fixture_receipt


class TimerEvidenceTest(unittest.TestCase):
    def test_preserves_materialized_clock_and_deadlines(self):
        checkpoint = "old output\nLOOTR_FIXTURE_TIMERS=41,1200,41\nother output"
        self.assertEqual(timer_evidence(checkpoint, True), {
            "refresh_initial_delay_ticks": 1200, "decay_due": True,
            "destination_game_time": 41, "refresh_at": 1200, "decay_at": 41,
        })

    def test_refuses_missing_malformed_and_duplicate_checkpoints(self):
        valid = "LOOTR_FIXTURE_TIMERS=1,1201,1"
        for output in ("", valid + "\n" + valid, "LOOTR_FIXTURE_TIMERS=1,1201,1 trailing",
                       "LOOTR_FIXTURE_TIMERS=-1,5,-1"):
            with self.subTest(output=output), self.assertRaisesRegex(SystemExit, "one checked"):
                timer_evidence(output, True)

    def test_requires_exact_due_decay_and_future_refresh_in_signed_range(self):
        for values in ("41,41,41", "41,1242,41", "41,42,40", "41,42,42",
                       "9223372036854775807,9223372036854775808,9223372036854775807"):
            with self.subTest(values=values), self.assertRaisesRegex(SystemExit, "Invalid destination"):
                timer_evidence("LOOTR_FIXTURE_TIMERS=" + values, True)

    def test_untimed_export_has_no_timer_checkpoint(self):
        self.assertIsNone(timer_evidence("ordinary result", False))
        with self.assertRaisesRegex(SystemExit, "untimed"):
            timer_evidence("LOOTR_FIXTURE_TIMERS=0,1200,0", False)


class FixtureReceiptTest(unittest.TestCase):
    def test_requires_the_reported_dimension_for_signed_coordinates(self):
        receipt = "LOOTR_FIXTURE_POS=-273,82,291\nLOOTR_FIXTURE_DIMENSION=minecraft:the_end\n"
        self.assertEqual(fixture_receipt(receipt, "end"), ("-273,82,291", "minecraft:the_end"))
        for output, dimension in [(receipt, "nether"), (receipt * 2, "end"),
                                  (receipt.splitlines()[0], "end")]:
            with self.subTest(output=output, dimension=dimension), self.assertRaises(ValueError):
                fixture_receipt(output, dimension)


if __name__ == "__main__":
    unittest.main()
