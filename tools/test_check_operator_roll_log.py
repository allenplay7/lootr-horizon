import unittest

import check_operator_roll_log as log


class RollLogTest(unittest.TestCase):
    fresh = "\n".join((log.ARMED + "true", log.PENDING, log.VANILLA))
    saved = log.ARMED + "false"
    obsolete = log.PREFIX + "roll pos=9 150 9 vanilla=false opener=false single_count=1"

    def test_all_three_processes_allow_exactly_the_original_vanilla_fill(self):
        log.verify_log(self.fresh, fresh=True)
        log.verify_log(self.saved, fresh=False)
        log.verify_log("other output\r\n" + self.saved + "\r\n", fresh=False)

    def test_silent_or_wrong_phase_log_cannot_pass(self):
        for body in ("", "Horizon started", self.saved):
            with self.subTest(body=body), self.assertRaisesRegex(ValueError, "arming marker"):
                log.verify_log(body, fresh=True)
        with self.assertRaisesRegex(ValueError, "arming marker"):
            log.verify_log("", fresh=False)
        with self.assertRaisesRegex(ValueError, "arming marker"):
            log.verify_log(log.ARMED + "true", fresh=False)

    def test_original_pending_and_roll_controls_are_mandatory(self):
        with self.assertRaisesRegex(ValueError, "pending chest"):
            log.verify_log(log.ARMED + "true", fresh=True)
        with self.assertRaisesRegex(ValueError, "loot rolls"):
            log.verify_log("\n".join((log.ARMED + "true", log.PENDING)), fresh=True)

    def test_obsolete_roll_or_duplicate_vanilla_fill_fails(self):
        for bad in (self.obsolete, log.VANILLA, log.VANILLA.replace("opener=false", "opener=true")):
            with self.subTest(bad=bad), self.assertRaisesRegex(ValueError, "loot rolls"):
                log.verify_log(self.fresh + "\n" + bad, fresh=True)
        with self.assertRaisesRegex(ValueError, "loot rolls"):
            log.verify_log(self.saved + "\n" + self.obsolete, fresh=False)

    def test_regenerated_fixture_does_not_count_as_a_restart(self):
        with self.assertRaisesRegex(ValueError, "pending chest"):
            log.verify_log(self.saved + "\n" + log.PENDING, fresh=False)


if __name__ == "__main__":
    unittest.main()
