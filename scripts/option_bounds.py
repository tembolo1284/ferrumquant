"""Exact single-expiry strike bounds for verified inverse option exports."""
import argparse
from collections import defaultdict
from fractions import Fraction as Q
from pathlib import Path

from option_research import encode, read_verified, require


def supports(book):
    """Return allowable slopes at each bid, or None for inconsistent quotes."""
    lines = []
    for x, bid, ask in book:
        low, high = Q(-1), Q(0)
        for y, _, cap in book:
            if y < x:
                low = max(low, (cap - bid) / (y - x))
            if y > x:
                high = min(high, (cap - bid) / (y - x))
        if ask < 0 or bid > ask or low > high or (bid > 0 and low == 0):
            return None
        lines.append((x, bid, low, high))
    return lines


def bounds(quotes, target):
    """Normalized calls in exact units. Return infimum, supremum and attainment."""
    t = Q(target)
    book = [(Q(0), Q(1), Q(1))]
    for strike, bid, ask in quotes:
        x, b, a = map(Q, (strike, bid, ask))
        require(x > 0 and b <= a, "strike or spread")
        book.append((x, b, a))
    xs = {x for x, _, _ in book[1:]}
    require(len(xs) == len(book)-1 and t not in xs and any(x < t for x in xs)
            and any(x > t for x in xs), "need distinct strikes bracketing target")
    lines = supports(book)
    if lines is None:
        return None

    low = Q(0)
    for x, bid, s_min, s_max in lines:
        low = max(low, bid + (t - x) * (s_min if t > x else s_max))
    high = min(a + max(Q(0), x - t) for x, _, a in book)
    for x, _, a in book:
        for y, _, b in book:
            if x < t < y:
                high = min(high, (a * (y - t) + b * (t - x)) / (y - x))
    require(low <= high, "empty interval")

    def attained(p):
        return supports(book + [(t, p, p)]) is not None

    return low, high, attained(low), attained(high)


def relation(interval, bid, ask):
    lo, hi, closed_lo, closed_hi = interval
    require(bid <= ask, "crossed spread")

    def below(p):
        return p < lo or (p == lo and not closed_lo)

    def above(p):
        return p > hi or (p == hi and not closed_hi)

    if below(ask):
        return "below"
    if above(bid):
        return "above"
    return "partial" if below(bid) or above(ask) else "contained"


def evaluate(row, peers):
    # Only retained quotes enter the forward and price limits.
    require(len(peers) == 4, "need four retained strikes")
    f = sorted(Q(p["forward_usd"]) for p in peers)[2]
    require(f > 0 and all(abs(Q(p["forward_usd"]) / f - 1) <= Q(1, 1000)
                          for p in peers), "training forward")

    def quote(p):
        x = Q(p["strike_usd"]) / f
        q = p["coin_per_base"]
        bid, ask = Q(q["bid"]), Q(q["ask"])
        require(0 < bid <= ask and p["right"] in ("C", "P"), "invalid option")
        shift = 1 - x if p["right"] == "P" else Q(0)
        return x, bid + shift, ask + shift

    target = Q(row["strike_usd"]) / f
    interval = bounds([quote(p) for p in peers], target)
    v = row["valuation"]
    require(float(f) == v["training_forward_usd"] and v["premium_unit"] == "UNIT/base", "basis")
    stress = v["stressed"]
    out = dict(forward_usd=str(f), model_class=stress["class"])
    if interval is None:
        return dict(out, relation="infeasible_training")
    _, bid, ask = quote(row)
    lo, hi, lc, hc = interval
    shift = 1 - target if row["right"] == "P" else Q(0)
    premium = lo - shift, hi - shift, lc, hc
    return dict(out, low=str(premium[0]), high=str(premium[1]), low_closed=lc, high_closed=hc,
                relation=relation(interval, bid, ask),
                stress_range=relation(premium, Q(str(stress["low"])), Q(str(stress["high"]))))


def report(folder, pin):
    rows = read_verified(folder, pin)
    groups = defaultdict(list)
    for r in rows:
        require(r["quote"] == "USD" and r["base"] == r["settlement"] in ("BTC", "ETH")
                and r["venue"] == "deribit", "unsupported contract")
        groups[r["cutoff_us"], r["base"], r["expiry_ms"]].append(r)
    results = []
    for block in groups.values():
        require(len(block) == len({r["strike_usd"] for r in block}) == 5, "strike grid")
        for r in block:
            item = dict(cutoff_us=r["cutoff_us"], symbol=r["symbol"], status=r["status"])
            if r["status"] == "valued":
                item.update(evaluate(r, [p for p in block if p is not r]))
            else:
                require(r["status"] in ("excluded", "rejected"), "unknown status")
                item["reason"] = r["reason"]
            results.append(item)
    results.sort(key=lambda r: (r["cutoff_us"], r["symbol"]))
    return dict(schema="fq.inverse.strike_bounds.v1", research_only=True, premium_unit="UNIT/base",
                source_manifest_sha256=pin, rows=results)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("folder", type=Path)
    cli.add_argument("manifest_sha256")
    cli.add_argument("output", type=Path)
    args = cli.parse_args()
    data = encode(report(args.folder, args.manifest_sha256))
    with args.output.open("xb") as dest:
        dest.write(data)
