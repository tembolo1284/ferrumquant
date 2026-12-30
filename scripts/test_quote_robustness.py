import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from option_research import export, records
from quote_robustness import assess, panel, report
from test_option_research import fixture


class Robustness(unittest.TestCase):
    early = [("e", 1, ".09", ".11")]

    def test_calendar(self):
        r = assess(self.early, [("l", 1, ".12", ".14")], verify=True)
        self.assertTrue(r["some"] and r["midpoints"] and r["all_prices"])
        self.assertEqual((r["radius"], r["closed"]), ("3/2", True))
        self.assertEqual(r["binding"], dict(rule="calendar", high="e", caps=["l"]))

    def test_cross_expiry_chord(self):
        later = [("l", ".8", ".3", ".3"), ("r", "1.2", ".1", ".1")]
        r = assess([("e", 1, ".15", ".19")], later, verify=True)
        self.assertEqual(r["radius"], "3/2")
        self.assertEqual(r["binding"], dict(rule="chord", high="e", caps=["l", "r"]))

    def test_open_positive_tail(self):
        early = [("x", 1, ".1", ".2"), ("y", 2, ".05", ".10")]
        r = assess(early, [("z", 2, ".4", ".4")], verify=True)
        self.assertEqual((r["radius"], r["closed"], r["all_prices"]), ("1", False, False))

    def test_closed_touch(self):
        r = assess(self.early, [("l", 1, ".11", ".13")], verify=True)
        self.assertEqual((r["radius"], r["closed"], r["all_prices"]), ("1", True, True))

    def test_intrinsic_floor(self):
        r = assess([("e", ".8", ".21", ".23")], [("l", 1, ".4", ".4")], verify=True)
        self.assertEqual((r["radius"], r["binding"]["rule"]), ("2", "floor"))

    def test_no_midpoint(self):
        for bid, ask, some in [(".08", ".10", True), (".06", ".07", False)]:
            r = assess(self.early, [("l", 1, bid, ask)], verify=True)
            self.assertEqual(r["some"], some)
            self.assertFalse(r["midpoints"] or r["all_prices"])
            self.assertIsNone(r["radius"])

    def test_zero_radius(self):
        r = assess(self.early, [("l", 1, ".1", ".1")], verify=True)
        self.assertEqual((r["radius"], r["closed"], r["all_prices"]), ("0", True, False))

    def test_locked(self):
        r = assess([("e", 1, ".1", ".1")], [("l", 1, ".2", ".2")], verify=True)
        self.assertTrue(r["all_prices"])
        self.assertIsNone(r["radius"])

    def test_invalid_books(self):
        for late in ([], self.early, [("a", 1, 1, 0)],
                     [("a", 1, 0, 1), ("b", 1, 0, 1)]):
            with self.assertRaises(ValueError):
                assess(self.early, late)

    def test_order_and_status(self):
        rows = records(*fixture())
        expected = list(panel(rows))
        for r in rows:
            r.pop("valuation", None)
            r["status"] = "rejected"
        self.assertEqual(list(panel(reversed(rows))), expected)
        self.assertTrue(expected[0]["some"])
        self.assertFalse(expected[0]["midpoints"])

    def test_separation(self):
        for field, value in (("base", "ETH"), ("quote", "USDT"), ("cutoff_us", 1),
                             ("forward_usd", "102"), ("expiry_ms", 0)):
            rows = records(*fixture())
            rows[0][field] = value
            with self.assertRaises(ValueError):
                list(panel(rows))

    def test_verified_input(self):
        with TemporaryDirectory() as tmp:
            folder = Path(tmp)/"bundle"
            pin = export(*fixture(), folder)
            self.assertEqual(len(report(folder, pin)["groups"]), 1)
            with self.assertRaises(ValueError):
                report(folder, "0"*64)
            with (folder/"records.jsonl").open("ab") as out:
                out.write(b" ")
            with self.assertRaises(ValueError):
                report(folder, pin)


if __name__ == "__main__":
    unittest.main()
