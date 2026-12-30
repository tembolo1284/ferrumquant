import tempfile
import unittest
from pathlib import Path
from statistics import NormalDist

import option_research as rv


def fixture():
    cut = 1706256000000000 - 31_536_000_000_000
    iv = 2 * NormalDist().inv_cdf(0.5625)
    panel, results = [], []
    for label, end in [("26JAN24", 1706256000000), ("29MAR24", 1711699200000)]:
        for k in range(98, 103):
            symbol = f"BTC-{label}-{k}-C"
            key = f"{cut} {symbol}"
            panel.append(f"{key} {cut-2} {cut-1} {end} {k} 100 0.120 0.14 0.13 30 35 32")
            if k in (98, 102):
                results.append(f"edge {key}")
            elif k == 100 and label == "26JAN24":
                m = f"1 1 2 0.125 {iv} 0 0 0 0 0.124 0.126 0.124 0.135"
                results.append(f"rv {key} BTC-26JAN24-99-C 0.000025 100 1 0.12 0.13 "
                               f"{iv} Inside Mixed 0 0 0 0 {m} {m}")
            else:
                results.append(f"reject {key} Shared Up: calendar crossing")
    return tuple("\n".join(lines).encode() for lines in (panel, results))


class Research(unittest.TestCase):
    def setUp(self):
        self.p, self.log = fixture()
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.out = Path(temp.name) / "bundle"

    def test_round_trip(self):
        pin = rv.export(self.p, self.log, self.out)
        rows = rv.read_verified(self.out, pin)
        r, = [x for x in rows if x["status"] == "valued"]
        self.assertEqual((r["quote"], r["settlement"], r["coin_per_base"]["bid"]), ("USD", "BTC", "0.120"))
        self.assertTrue(r["mark_outside"])
        v = r["valuation"]
        self.assertEqual((v["premium_unit"], v["mid"], v["iv_unit"]), ("UNIT/base", 0.125, "decimal"))
        self.assertEqual((v["fixed"]["class"], v["stressed"]["class"]), ("Inside", "Mixed"))
        self.assertTrue(v["models"]["Shared"]["switched"])

    def test_omit_target_before_forward(self):
        lines = self.p.decode().splitlines()
        for i, f in enumerate(("99.98", "99.99", "99.97", "100", "100.01")):
            fields = lines[i].split()
            fields[6] = f
            lines[i] = " ".join(fields)
        rows = rv.records("\n".join(lines).encode(), self.log)
        r, = [x for x in rows if x["status"] == "valued"]
        self.assertEqual(r["forward_usd"], "99.97")
        self.assertEqual(r["valuation"]["training_forward_usd"], 100)

    def test_non_values(self):
        rows = rv.records(self.p, self.log)
        self.assertEqual(sum(r.get("reason") == "endpoint" for r in rows), 4)
        self.assertEqual(sum(r.get("reason") == "Shared Up: calendar crossing" for r in rows), 5)
        self.assertEqual(sum("valuation" in r for r in rows), 1)

    def test_bands(self):
        for prices, label, edge in [([1, 2], "Rich", -1), ([6], "Cheap", 1),
                                    ([3, 5], "Inside", 0), ([2, 6], "Mixed", 0)]:
            b = rv.band(prices, 3, 5)
            self.assertEqual((b["class"], b["edge"]), (label, edge))

    def test_order(self):
        rows = rv.records(self.p, self.log)
        self.assertEqual(rows, rv.records(*(b"\n".join(reversed(x.splitlines())) for x in (self.p, self.log))))

    def test_coverage(self):
        for bad in (self.log + b"\n" + self.log, self.log.split(b"\n", 1)[1],
                    self.log.replace(b"edge", b"reject", 1), self.log.replace(b"BTC", b"ETH", 1)):
            with self.assertRaises(ValueError):
                rv.records(self.p, bad)

    def test_panel(self):
        for bad in (self.p + b"\n" + self.p, self.p.replace(b"0.120", b"NaN"),
                    self.p.replace(b"0.120", b"0.15"), self.p.replace(b"1706256000000", b"1706256000001"),
                    self.p.replace(b" 98 ", b" 99 ")):
            with self.assertRaises(ValueError):
                rv.records(bad, self.log)

    def test_clock(self):
        fields = self.p.splitlines()[0].split()
        cut = int(fields[0])
        for i, t in [(2, cut - 10000001), (3, cut + 1), (3, cut - 3)]:
            with self.assertRaises(ValueError):
                rv.records(self.p.replace(fields[i], str(t).encode()), self.log)

    def test_bad_scores(self):
        for i, value in [(3, "BTC-26JAN24-101-C"), (4, "0"), (5, "101"), (6, "1.1"), (7, "0.11"),
                         (9, "0.3"), (11, "Inside"), (14, "1"), (17, "1369"), (19, "0.12"),
                         (22, "1"), (27, "0.115"), (34, "0.1"), (41, "inf")]:
            lines = self.log.decode().splitlines()
            fields = lines[2].split()
            fields[i] = value
            lines[2] = " ".join(fields)
            with self.subTest(i=i), self.assertRaises(ValueError):
                rv.records(self.p, "\n".join(lines).encode())

    def test_no_partial_on_bad_input(self):
        with self.assertRaises(ValueError):
            rv.export(self.p, self.log.replace(b"Shared Up: calendar crossing", b""), self.out)
        self.assertFalse(self.out.exists())

    def test_no_overwrite(self):
        pin = rv.export(self.p, self.log, self.out)
        with self.assertRaises(FileExistsError):
            rv.export(self.p, self.log, self.out)
        self.assertEqual(len(rv.read_verified(self.out, pin)), 10)

    def test_wrong_pin(self):
        rv.export(self.p, self.log, self.out)
        with self.assertRaises(ValueError):
            rv.read_verified(self.out, "0" * 64)

    def test_tampered_records(self):
        pin = rv.export(self.p, self.log, self.out)
        p = self.out / "records.jsonl"
        p.write_bytes(p.read_bytes().replace(b"BTC", b"ETH"))
        with self.assertRaises(ValueError):
            rv.read_verified(self.out, pin)


if __name__ == "__main__":
    unittest.main()
