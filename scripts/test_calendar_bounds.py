import unittest
from fractions import Fraction as Q
from pathlib import Path
from tempfile import TemporaryDirectory

from option_bounds import bounds, evaluate, project, report
from option_research import export, records
from test_option_research import fixture


class Calendar(unittest.TestCase):
    grid = [(".5", ".5", ".5"), ("1.5", 0, 0)]
    peer = [(".8", ".3", ".3"), ("1.2", ".1", ".1")]

    def test_later_cap(self):
        self.assertEqual(project(self.grid, 1, self.peer),
                         ((0, Q(1, 5), True, True), Q(-1, 8)))

    def test_earlier_floor(self):
        self.assertEqual(project(self.grid, 1, self.peer, late=True),
                         ((Q(1, 6), Q(1, 4), True, True), Q(-1, 5)))

    def test_same_coordinate(self):
        lock = [(1, ".15", ".15")]
        self.assertEqual(project(self.grid, 1, lock)[0][1], Q(".15"))
        self.assertEqual(project(self.grid, 1, lock, late=True)[0][0], Q(".15"))

    def test_nonlocal_cap_raises_lower_bound(self):
        own = [(".8", ".32", ".32"), ("1.5", 0, 0)]
        self.assertEqual(bounds(own, 1)[0], Q(".15"))
        result, gap = project(own, 1, [(".6", ".44", ".44")])
        self.assertEqual(result[0], Q(".2"))
        self.assertIsNone(gap)

    def test_individually_feasible_crossing(self):
        front = [(".5", ".55", ".55"), ("1.5", 0, 0)]
        self.assertIsNotNone(bounds(front, 1))
        self.assertIsNotNone(bounds(self.grid, 1))
        self.assertEqual(project(front, 1, self.grid), (None, None))
        self.assertEqual(project(self.grid, 1, front, late=True), (None, None))

    def test_open_tail(self):
        q = [(".5", ".5", ".5"), ("1.5", ".05", ".7")]
        self.assertEqual(project(q, 1, [(1, ".5", ".8")]),
                         ((Q(".05"), Q(".5"), False, False), 0))

    def test_invalid_other(self):
        for peer in ([], self.peer * 2, [(1, ".2", ".1")]):
            with self.assertRaises(ValueError):
                project(self.grid, 1, peer, late=True)
        self.assertIsNone(project(self.grid, 1, [(1, ".2", ".2"), (2, ".2", ".2")])[0])

    def test_known_ordered_distributions(self):
        for n in range(1, 9):
            def price(k, d):
                return sum(max(0, z - k) for z in (1 - d, 1 + d)) / Q(2)

            books = []
            for j in range(2):
                d = Q(n + j, 10)
                books.append([(k, price(k, d), price(k, d))
                              for k in map(Q, (".4", ".8", "1.2", "1.6"))])
            for i in range(2):
                lo, hi, lc, hc = project(books[i], 1, books[1-i], late=bool(i))[0]
                value = Q(n + i, 20)
                self.assertTrue((lo < value or lo == value and lc)
                                and (value < hi or value == hi and hc))

    def sample(self):
        rows = records(*fixture())
        target, = [r for r in rows if r["status"] == "valued"]
        same = [r for r in rows if r["expiry_ms"] == target["expiry_ms"]]
        return target, [r for r in same if r != target], [r for r in rows if r not in same]

    def test_separate_forwards_and_puts(self):
        t, own, peer = self.sample()
        ref = evaluate(t, own, peer)
        for p in peer:
            p.update(forward_usd="200", strike_usd=2*p["strike_usd"], right="P")
            for side in ("bid", "ask"):
                q = p["coin_per_base"]
                q[side] = str(Q(q[side]) + Q(p["strike_usd"], 200) - 1)
        self.assertEqual(evaluate(t, own, peer), dict(ref, other_forward_usd="200"))

    def test_target_isolation(self):
        t, own, peer = self.sample()
        ref = evaluate(t, own, peer)
        t.update(forward_usd="500", coin_per_base=dict(bid=".7", ask=".8"))
        self.assertEqual(evaluate(t, own, peer), dict(ref, relation="above"))

    def test_pair_identity(self):
        for k, v in (("cutoff_us", 0), ("expiry_ms", 0), ("base", "ETH"), ("forward_usd", "110")):
            t, own, peer = self.sample()
            peer[-1][k] = v
            with self.assertRaises(ValueError):
                evaluate(t, own, peer)

    def test_verified_export(self):
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "bundle"
            pin = export(*fixture(), path)
            data = report(path, pin, calendar=True)
            self.assertEqual(data["schema"], "fq.inverse.calendar_bounds.v1")
            self.assertEqual(sum(r.get("reason") == "endpoint" for r in data["rows"]), 4)
            self.assertEqual(sum(r["status"] == "rejected" for r in data["rows"]), 5)
            r, = [x for x in data["rows"] if x["status"] == "valued"]
            self.assertEqual(r["independent_gap"], "-1/100")
            with self.assertRaises(ValueError):
                report(path, "0"*64, calendar=True)


if __name__ == "__main__":
    unittest.main()
