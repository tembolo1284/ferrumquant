import unittest
from fractions import Fraction as Q
from pathlib import Path
from tempfile import TemporaryDirectory

from option_bounds import bounds, evaluate, relation, report
from option_research import export
from test_option_research import fixture


def option(k, price, right="C"):
    return dict(strike_usd=k, forward_usd="100", right=right,
                coin_per_base=dict(bid=price, ask=price))


class StrikeBounds(unittest.TestCase):
    def test_exact_interpolation(self):
        quotes = [("0.5", "0.6", "0.6"), ("1.5", "0.1", "0.1")]
        expected = Q("0.2"), Q("0.35"), True, True
        self.assertEqual(bounds(quotes, 1), expected)
        self.assertEqual(bounds(quotes[::-1], 1), expected)

    def test_open_tail_limits(self):
        limits = bounds([("0.5", "0.5", "0.5"), ("1.5", "0.05", "0.7")], 1)
        self.assertEqual(limits, (Q("0.05"), Q("0.5"), False, False))
        a, b = limits[:2]
        self.assertEqual(relation(limits, a, a), "below")
        self.assertEqual(relation(limits, b, b), "above")
        self.assertEqual(relation(limits, a, b), "partial")

    def test_zero_tail(self):
        limits = bounds([("0.5", "0.5", "0.5"), ("1.5", 0, 0)], 1)
        self.assertEqual(limits, (0, Q("0.25"), True, True))
        self.assertEqual(relation(limits, 0, Q("0.25")), "contained")

    def test_infeasible_training(self):
        for a, b in [("0.49", "0"), ("0.5", "0.5"), ("0.5", "0.55"), ("0.9", "0.1")]:
            self.assertIsNone(bounds([("0.5", a, a), ("1.5", b, b)], 1))

    def test_interval_quotes_can_restore_feasibility(self):
        self.assertIsNotNone(bounds([("0.5", "0.5", "0.9"), ("1.5", "0.1", "0.1")], 1))

    def test_bad_grid(self):
        q = [(1, "0.1", "0.2"), (3, 0, "0.05")]
        for rows, k in [(q, 1), (q, 4), (q, "0.8"), (q + q, 2), (q + [(4, 1, 0)], 2)]:
            with self.assertRaises(ValueError):
                bounds(rows, k)

    def test_wider_spreads_never_tighten(self):
        a = bounds([("0.6", "0.55", "0.55"), ("1.4", "0.14", "0.14")], 1)
        b = bounds([("0.6", "0.45", "0.65"), ("1.4", "0.1", "0.2")], 1)
        self.assertLessEqual(b[0], a[0])
        self.assertGreaterEqual(b[1], a[1])

    def test_known_distributions(self):
        grid = [Q(i, 10) for i in (5, 7, 9, 12, 16)]
        for n in range(1, 10):
            d = Q(n, 10)
            prices = [sum(max(0, x - k) for x in (1 - d, 1 + d)) / Q(2) for k in grid]
            for j in range(1, 4):
                q = [(k, p, p) for k, p in zip(grid, prices) if k != grid[j]]
                self.assertEqual(relation(bounds(q, grid[j]), prices[j], prices[j]), "contained")

    def test_put_parity_and_target_isolation(self):
        peers = [option(50, "0.05", "P"), option(80, "0.1", "P"),
                 option(110, "0.12"), option(150, "0.04")]
        t = option(90, "0.23")
        t["valuation"] = dict(training_forward_usd=100, premium_unit="UNIT/base",
                              stressed={"class": "Mixed", "low": 0.21, "high": 0.27})
        a = evaluate(t, peers)
        t.update(option(90, "0.13", "P"), forward_usd="200")
        b = evaluate(t, peers)
        for key in ("low", "high"):
            self.assertEqual(Q(a[key]) - Q(b[key]), Q("0.1"))
        self.assertEqual(a["relation"], b["relation"])
        t.update(option(90, "0.001", "P"))
        c = evaluate(t, peers)
        self.assertEqual((b["low"], b["high"]), (c["low"], c["high"]))
        self.assertEqual(c["relation"], "below")

    def test_locked_positive_plateau(self):
        with TemporaryDirectory() as d:
            folder = Path(d) / "export"
            panel, log = fixture()
            panel = panel.replace(b"0.120 0.14 0.13", b"0.12 0.12 0.12", 2)
            pin = export(panel, log, folder)
            rows = report(folder, pin)["rows"]
            self.assertEqual(sum(r.get("relation") == "infeasible_training" for r in rows), 1)

    def test_forward_mismatch(self):
        peers = [option(k, "0.1") for k in (80, 90, 110, 120)]
        row = option(100, "0.15")
        row["valuation"] = dict(training_forward_usd=101, premium_unit="UNIT/base")
        with self.assertRaisesRegex(ValueError, "basis"):
            evaluate(row, peers)

    def test_verified_bundle(self):
        with TemporaryDirectory() as d:
            folder = Path(d) / "export"
            pin = export(*fixture(), folder)
            rows = report(folder, pin)["rows"]
            self.assertEqual(sum(r.get("reason") == "endpoint" for r in rows), 4)
            self.assertEqual(sum(r["status"] == "rejected" for r in rows), 5)
            self.assertEqual(sum(r.get("relation") == "partial" for r in rows), 1)
            with self.assertRaises(ValueError):
                report(folder, "0" * 64)


if __name__ == "__main__":
    unittest.main()
