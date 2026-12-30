"""Offline inverse-v1 option evidence for research. Standard library only."""
import argparse
import hashlib
import json
import math
import re
from collections import Counter, defaultdict
from datetime import datetime, timezone
from pathlib import Path

SCHEMA = "fq.inverse.relative.v1"
MODES = ("PerExpiry", "Shared")


def require(ok, message):
    if not ok:
        raise ValueError(message)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def encode(value):
    return (json.dumps(value, sort_keys=True, separators=(",", ":"), allow_nan=False) + "\n").encode()


def uint(s):
    require(re.fullmatch(r"0|[1-9][0-9]{0,17}", s), "invalid integer")
    return int(s)


def number(s):
    require(re.fullmatch(r"-?[0-9]+(?:\.[0-9]+)?(?:[eE][+-]?[0-9]+)?", s), "invalid decimal")
    v = float(s)
    require(math.isfinite(v), "nonfinite")
    return v


def index(data, offset):
    result = {}
    for line in data.decode("ascii").splitlines():
        fields = line.split()
        require(len(fields) >= offset + 2, "short row")
        key = uint(fields[offset]), fields[offset + 1]
        require(key not in result, f"duplicate {key}")
        result[key] = fields
    return result


def observation(cut, symbol, x):
    require(len(x) == 13, "panel width")
    base, date, strike, right = symbol.split("-")
    source, received, expiry, k = map(uint, x[2:6])
    require(base in ("BTC", "ETH") and right in ("C", "P") and strike == x[5] and k > 0, "symbol")
    require(0 < source <= received <= cut < expiry * 1000 and cut % 1000 == 0
            and cut - source <= 10_000_000, "clock")
    require(expiry % 86_400_000 == 28_800_000 and expiry < 4102444800000, "expiry")
    d = datetime.fromtimestamp(expiry // 1000, timezone.utc)
    mon = "JAN FEB MAR APR MAY JUN JUL AUG SEP OCT NOV DEC".split()[d.month - 1]
    require(d.year >= 2000 and date == f"{d.day}{mon}{d.year % 100:02}", "expiry label")
    f, b, m, a, *vols = map(number, x[6:])
    require(f > 0 and min(vols) > 0 and 0 < b <= a and m > 0, "quote")
    sides = ("bid", "mark", "ask")
    return dict(schema=SCHEMA, research_only=True, venue="deribit", symbol=symbol,
                base=base, quote="USD", settlement=base, right=right, strike_usd=k,
                expiry_ms=expiry, cutoff_us=cut, source_us=source, received_us=received,
                forward_usd=x[6], coin_per_base=dict(zip(sides, x[7:10])),
                venue_iv_pct=dict(zip(sides, x[10:])), mark_outside=not b <= m <= a)


def band(prices, bid, ask):
    lo, hi = min(prices), max(prices)
    if hi < bid:
        label, edge = "Rich", hi - bid
    elif lo > ask:
        label, edge = "Cheap", lo - ask
    else:
        label = "Inside" if bid <= lo and hi <= ask else "Mixed"
        edge = 0.0
    return {"low": lo, "high": hi, "class": label, "edge": edge}


def valuation(r, peers, x):
    require(len(x) == 42 and x[0] == "rv", "valuation shape")
    strike = r["strike_usd"]
    near = min(peers, key=lambda k: (abs(k - strike), k))
    h, f, k, b, a, iv = map(number, x[4:10])
    quote = r["coin_per_base"]
    require(x[3] == peers[near]["symbol"] and h == 0.000025, "shock")
    require(f == sorted(float(y["forward_usd"]) for y in peers.values())[2]
            and k == strike / f and k > 0, "training forward")
    require((b, a) == (float(quote["bid"]), float(quote["ask"])), "spread")
    mid, scale = (b + a) / 2, max((a - b) / 2, 0.0001)
    w = 1 if r["right"] == "C" else -1
    years = (r["expiry_ms"] - r["cutoff_us"] // 1000) / 31_536_000_000
    lo, hi = max(w * (1 - k), 0), 1 if w == 1 else k

    def reprice(vol, price):
        require(0 < vol <= 5 and lo < price < hi, "Black bounds")
        s = vol * math.sqrt(years)
        require(s > 0, "zero deviation")
        z = -math.log(k) / s + s / 2

        def cdf(t):
            return math.erfc(-w * t / math.sqrt(2)) / 2

        require(abs(w * (cdf(z) - k * cdf(z - s)) - price) < 1e-10, "Black price")

    reprice(iv, mid)
    models, prices, vols, fixed, selected = {}, [], [], [], []
    for mode, i in zip(MODES, (16, 29)):
        win, down, up = map(uint, x[i:i+3])
        p, v, err, scaled, dv, edge, fd, fu, rd, ru = map(number, x[i+3:i+13])
        require(max(win, down, up) < 1369 and (win != down or fd == rd)
                and (win != up or fu == ru), "basis winners")
        reprice(v, p)
        require(err == p - mid and scaled == err / scale and dv == v - iv
                and edge == band([p], b, a)["edge"], "residual")
        require(all(lo <= y <= hi for y in (fd, fu, rd, ru)), "stress bounds")
        models[mode] = dict(winner=win, fair=p, iv=v, error=err, scaled_error=scaled,
                            iv_error=dv, edge=edge, switched=down != win or up != win,
                            down=dict(winner=down, fixed=fd, reselected=rd),
                            up=dict(winner=up, fixed=fu, reselected=ru))
        prices.append(p)
        vols.append(v)
        fixed.extend((fd, fu))
        selected.extend((rd, ru))
    initial = band(prices, b, a)
    stressed = band(prices + fixed + selected, b, a)
    dp, dv = abs(prices[0] - prices[1]), abs(vols[0] - vols[1])
    require(x[10:12] == [initial["class"], stressed["class"]] and
            list(map(number, x[12:16])) == [initial["edge"], stressed["edge"], dp, dv], "bands")
    return dict(premium_unit="UNIT/base", iv_unit="decimal", training_forward_usd=f,
                k_over_f=k, neighbour=x[3], step=h, mid=mid, mid_iv=iv, scale=scale,
                models=models, premium_gap=dp, iv_gap=dv, initial=initial,
                fixed=band(prices + fixed, b, a), stressed=stressed)


def records(panel, log):
    ticks, results = index(panel, 0), index(log, 1)
    require(ticks and ticks.keys() == results.keys(), "coverage")
    groups = defaultdict(lambda: defaultdict(dict))
    rows = []
    for key in sorted(ticks):
        r = observation(*key, ticks[key])
        block = groups[key[0], r["base"]][r["expiry_ms"]]
        require(r["strike_usd"] not in block, "duplicate strike")
        block[r["strike_usd"]] = r
        rows.append(r)
    require(len(groups) <= 128, "panel limit")
    for group in groups.values():
        require(len(group) == 2 and all(len(g) == 5 for g in group.values()), "expiry split")
        for block in group.values():
            for k, r in block.items():
                x = results[r["cutoff_us"], r["symbol"]]
                if k in (min(block), max(block)):
                    require(x[0] == "edge" and len(x) == 3, "expected endpoint")
                    r.update(status="excluded", reason="endpoint")
                elif x[0] == "reject":
                    require(len(x) > 3, "empty rejection")
                    r.update(status="rejected", reason=" ".join(x[3:]))
                else:
                    peers = {s: y for s, y in block.items() if s != k}
                    r.update(status="valued", valuation=valuation(r, peers, x))
    return rows


def export(panel, log, folder):
    rows = records(panel, log)
    data = b"".join(map(encode, rows))
    manifest = encode(dict(schema=SCHEMA, research_only=True, producer="crypto_relative_value/v1",
                           panel_sha256=digest(panel), relative_sha256=digest(log),
                           records_sha256=digest(data), rows=len(rows),
                           counts=dict(Counter(r["status"] for r in rows))))
    folder.mkdir()
    (folder / "records.jsonl").write_bytes(data)
    (folder / "manifest.json").write_bytes(manifest)
    return digest(manifest)


def read_verified(folder, expected):
    raw = (folder / "manifest.json").read_bytes()
    require(digest(raw) == expected, "untrusted manifest")
    m = json.loads(raw)
    require(m["schema"] == SCHEMA and m["research_only"] is True, "unsupported manifest")
    data = (folder / "records.jsonl").read_bytes()
    require(digest(data) == m["records_sha256"], "records changed")
    rows = [json.loads(line) for line in data.splitlines()]
    require(len(rows) == m["rows"] and Counter(r["status"] for r in rows) == m["counts"], "counts")
    require(all(r["schema"] == SCHEMA and r["research_only"] is True for r in rows), "schema")
    return rows


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("panel", type=Path)
    cli.add_argument("relative", type=Path)
    cli.add_argument("folder", type=Path)
    args = cli.parse_args()
    print(export(args.panel.read_bytes(), args.relative.read_bytes(), args.folder))
