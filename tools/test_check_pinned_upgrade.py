import unittest
from pathlib import Path
from subprocess import CalledProcessError, CompletedProcess
from unittest.mock import patch

from check_pinned_upgrade import (DECEMBER_HORIZON, NOVEMBER_HORIZON, REV, VALIDATION_DATA_VERSIONS,
                                  VALIDATION_REVISIONS, timer_evidence, verify_horizon_source)
from java_save_fixture import default_owners, fixture_receipt, offline_uuid, opener_controls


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
    def test_opener_controls_are_joinable_and_do_not_overlap_saved_owners(self):
        owners = default_owners()
        controls = opener_controls(owners)
        self.assertEqual(set(controls), {"LootrHistory", "LootrVisual"})
        self.assertEqual(len(set(owners) | set(controls.values())), 4)
        self.assertEqual(offline_uuid("1234567890123456").version, 3)
        with self.assertRaisesRegex(ValueError, "distinct"):
            opener_controls((owners[0], controls["LootrHistory"]))
        for invalid in ("LootrFixtureHistory", "LootrFixtureVisual", "", "a b", "LootrΔ"):
            with self.subTest(name=invalid), self.assertRaisesRegex(ValueError, "Horizon login name"):
                offline_uuid(invalid)

    def test_requires_the_reported_dimension_for_signed_coordinates(self):
        receipt = "LOOTR_FIXTURE_POS=-273,82,291\nLOOTR_FIXTURE_DIMENSION=minecraft:the_end\n"
        self.assertEqual(fixture_receipt(receipt, "end"), ("-273,82,291", "minecraft:the_end"))
        for output, dimension in [(receipt, "nether"), (receipt * 2, "end"),
                                  (receipt.splitlines()[0], "end")]:
            with self.subTest(output=output, dimension=dimension), self.assertRaises(ValueError):
                fixture_receipt(output, dimension)


class HostPinTest(unittest.TestCase):
    def test_current_sdk_is_a_supported_unambiguous_default(self):
        self.assertCountEqual(VALIDATION_REVISIONS, (NOVEMBER_HORIZON, DECEMBER_HORIZON, REV))
        self.assertEqual(VALIDATION_DATA_VERSIONS[REV], 5141)

    @patch("check_pinned_upgrade.run")
    def test_selecting_december_requires_exact_clean_source(self, run):
        checkout = Path("disposable-source")
        run.side_effect = [CompletedProcess([], 0, DECEMBER_HORIZON + "\n"),
                           CompletedProcess([], 0)]
        verify_horizon_source(checkout, DECEMBER_HORIZON)
        self.assertEqual(run.call_args.args, (["git", "diff", "--quiet", "HEAD", "--"], checkout))
        run.reset_mock(side_effect=True)
        run.return_value = CompletedProcess([], 0, NOVEMBER_HORIZON + "\n")
        with self.assertRaisesRegex(SystemExit, "selected revision"):
            verify_horizon_source(checkout, DECEMBER_HORIZON)
        self.assertEqual(run.call_count, 1)

    @patch("check_pinned_upgrade.run")
    def test_refuses_unapproved_or_dirty_checkout(self, run):
        with self.assertRaisesRegex(SystemExit, "not a supported"):
            verify_horizon_source(Path("source"), "f" * 40)
        run.assert_not_called()
        run.side_effect = [CompletedProcess([], 0, DECEMBER_HORIZON + "\n"),
                           CalledProcessError(1, ["git", "diff"])]
        with self.assertRaises(CalledProcessError):
            verify_horizon_source(Path("source"), DECEMBER_HORIZON)


if __name__ == "__main__":
    unittest.main()
