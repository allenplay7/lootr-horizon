import unittest

import check_advancement_progress as qa


class Fixture:
    world = "lootr-qa-advancement-ci"
    host = "LootrHost"
    guest = "LootrGuest"

    def __init__(self):
        self.guests = [self.host, self.guest]
        self.scores = {self.host: 10}
        self.awards = {self.host: ["root", "1chest", "10loot"], self.guest: []}
        self.override = None
        self.calls = []
        self.status_reads = 0
        self.port = 25565

    def __call__(self, *args):
        self.calls.append(args)
        if args == ("state",):
            return {"world": self.world}
        if args == ("lan", "status"):
            self.status_reads += 1
            return {"host": self.host, "port": self.port, "open": True,
                    "guests": [{"name": name, "placed": True} for name in self.guests]}
        assert args[0] == "command", args
        line = args[1]
        if self.override and self.override[0] in line:
            return {"chat": self.override[1]}
        if line.startswith("scoreboard players get "):
            name = line.split()[3]
            if name in self.scores:
                return {"chat": [f"{name} has {self.scores[name]} [lootrqa]"]}
            return {"chat": [f"Can't get value of lootrqa for {name}; none is set"]}
        assert line.startswith("execute if entity @a[name="), line
        name = line.split("name=", 1)[1].split(",")[0]
        award = line.split("lootr:", 1)[1].split("=")[0]
        return {"chat": ["Test passed. Count: 1" if award in self.awards[name] else "Test failed"]}


class AdvancementObserverTests(unittest.TestCase):
    def setUp(self):
        self.fixture = Fixture()

    def observe(self, fixture=None, world=None, guest=None):
        return qa.observe(fixture or self.fixture, world or self.fixture.world,
                          guest or self.fixture.guest)

    def test_reports_per_recipient_state_and_treats_only_unset_scores_as_zero(self):
        result = self.observe()
        self.assertEqual(result["players"], {
            self.fixture.host: {"opens": 10, "awards": ["root", "1chest", "10loot"]},
            self.fixture.guest: {"opens": 0, "awards": []},
        })
        self.assertEqual(self.fixture.status_reads, 2)
        for args in self.fixture.calls:
            if args[0] == "command":
                self.assertTrue(args[1].startswith(("scoreboard players get ", "execute if entity ")))

    def test_invalid_score_is_not_zero(self):
        for line in ("Unknown scoreboard objective lootrqa",
                     "LootrGuest has 10 [other]",
                     "LootrHost has 2147483648 [lootrqa]"):
            with self.subTest(line=line):
                self.fixture.override = ("scoreboard", [line])
                with self.assertRaisesRegex(qa.FixtureError, "Invalid score"):
                    self.observe()

    def test_unknown_advancement_and_ambiguous_result_are_not_absent(self):
        for reply, message in ((["Unknown advancement 'lootr:root'"], "Cannot verify"),
                               (["Test passed", "Test failed"], "fresh command result"),
                               (["Test passed. Count: 2"], "Cannot verify")):
            with self.subTest(reply=reply):
                self.fixture.override = ("lootr:root", reply)
                with self.assertRaisesRegex(qa.FixtureError, message):
                    self.observe()

    def test_refuses_wrong_world_bad_name_and_unexpected_players_before_queries(self):
        with self.assertRaisesRegex(qa.FixtureError, "named disposable world"):
            self.observe(world="lootr-qa-advancement-other")
        with self.assertRaisesRegex(qa.FixtureError, "valid guest name"):
            self.observe(guest="Fixture,limit=9")
        for guest in ("OtherPlayer", self.fixture.host, self.fixture.host.lower()):
            self.fixture.guests = [self.fixture.host, self.fixture.guest, guest]
            with self.assertRaisesRegex(qa.FixtureError, "Only the named guest"):
                self.observe()
        self.assertFalse(any(args[0] == "command" for args in self.fixture.calls))

    def test_optional_local_row_and_session_check(self):
        self.fixture.guests.pop(0)
        self.observe()

        def changed(*args):
            if args == ("lan", "status") and self.fixture.status_reads == 3:
                self.fixture.port += 1
            return self.fixture(*args)

        with self.assertRaisesRegex(qa.FixtureError, "LAN changed"):
            self.observe(fixture=changed)


if __name__ == "__main__":
    unittest.main()
