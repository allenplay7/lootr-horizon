"""Modeled results for the two-client timer notice check."""
import unittest

from check_timer_feedback import FixtureError, classify, patterns, watch_open


class Client:
    def __init__(self, overlay, *, chat=(), screen="container"):
        self.overlay, self.chat, self.screen = overlay, list(chat), screen

    def __call__(self, operation, *args):
        if operation == "interact":
            return {}
        if operation == "state":
            return {"screen": self.screen}
        if operation == "messages":
            return {"actionbar": self.overlay}
        if operation == "events":
            return {"last": 3, "events": self.chat}
        raise AssertionError(operation)


class TimerFeedbackChecks(unittest.TestCase):
    def setUp(self):
        self.notices = patterns()

    def check_open(self, actor, guest, kind):
        return watch_open(actor, guest, (0, 100, 0), kind, "actor-canary",
                          "witness-canary", self.notices, settle=0)

    def test_counts_seconds_only_for_an_exact_latest_notice(self):
        self.assertEqual(classify("Lootr refresh in 12 s.", self.notices), ("refresh", 12))
        self.assertEqual(classify("This Lootr container has refreshed.", self.notices),
                         ("refreshed", None))
        for invalid in ("Lootr refresh in 0 s.", "Lootr refresh in 012 s.",
                        "Lootr refresh in 1 s. Extra information.", "lootr.message.refresh_in"):
            self.assertIsNone(classify(invalid, self.notices), invalid)

    def test_only_opener_can_replace_independent_control(self):
        note = "Lootr refresh started. Fresh loot in 12 s."
        self.assertEqual(self.check_open(Client(note), Client("witness-canary"), "refresh-start"), 12)
        for leaked in (note, None):
            with self.subTest(leaked=leaked), self.assertRaisesRegex(FixtureError, "bystander"):
                self.check_open(Client(note), Client(leaked), "refresh-start")

    def test_silent_case_requires_both_positive_controls(self):
        self.assertIsNone(self.check_open(Client("actor-canary"), Client("witness-canary"), "silent"))
        for unknown in (None, "Lootr decay in 3 s."):
            with self.subTest(unknown=unknown), self.assertRaisesRegex(FixtureError, "silent"):
                self.check_open(Client(unknown), Client("witness-canary"), "silent")

    def test_incorrect_timer_does_not_pass_as_any_valid_notice(self):
        with self.assertRaisesRegex(FixtureError, "received decay"):
            self.check_open(Client("Lootr decay in 10 s."), Client("witness-canary"), "refresh")

    def test_fresh_chat_leak_rejects_even_when_overlay_is_correct(self):
        note = "Lootr decay in 7 s."
        for seq in (3, 4):
            peer = Client("witness-canary", chat=[{"event": "chat", "seq": seq, "text": note}])
            if seq == 3:
                self.assertEqual(self.check_open(Client(note), peer, "decay"), 7)
            else:
                with self.assertRaisesRegex(FixtureError, "ordinary chat"):
                    self.check_open(Client(note), peer, "decay")

    def test_expired_decay_does_not_need_a_new_menu(self):
        self.assertIsNone(self.check_open(Client("This Lootr container has decayed.", screen="playing"),
                                          Client("witness-canary"), "decayed"))
