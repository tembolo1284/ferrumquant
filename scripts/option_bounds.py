"""Exact strike and optional two-expiry calendar bounds for verified inverse option exports."""
import argparse
from collections import defaultdict
from fractions import Fraction as Q
from pathlib import Path

from option_research import encode, read_verified, require


def supports(book, later=()):
    """Return allowable slopes at each bid, or None for inconsistent quotes."""
    lines = []
    for x, bid, ask in book:
        low, high = Q(-1), Q(0)
        for y, _, cap in (*book, *later):
            if y == x and cap < bid:
                return None
            if y < x:
                low = max(low, (cap - bid) / (y - x))
            if y > x:
                high = min(high, (cap - bid) / (y - x))
        if ask < 0 or bid > ask or low > high or (bid > 0 and low == 0):
            return None
        lines.append((x, bid, low, high))
    return lines


def anchored(quotes):
    book = [(Q(0), Q(1), Q(1))]
    for strike, bid, ask in quotes:
        x, b, a = map(Q, (strike, bid, ask))
        require(x > 0 and b <= a, "strike or spread")
        book.append((x, b, a))
    require(len({x for x, _, _ in book}) == len(book), "duplicate strike")
    return book


def limits(lines, book, t):
    """Project bid supports and ask caps onto one coordinate."""
    low = Q(0)
    for x, bid, s_min, s_max in lines:
        low = max(low, bid + (t - x) * (s_min if t > x else s_max))
    high = min(a + max(Q(0), x - t) for x, _, a in book)
    for x, _, a in book:
        for y, _, b in book:
            if x < t < y:
                high = min(high, (a * (y - t) + b * (t - x)) / (y - x))
    require(low <= high, "empty interval")

    return low, high


def project(quotes, target, other=(), *, late=False):
    """Return the target interval and the independent call gap, when available."""
    t = Q(target)
    own = anchored(quotes)
    xs = [x for x, _, _ in own[1:]]
    require(xs and min(xs) < t < max(xs) and t not in xs, "need strikes bracketing target")
    require(other or not late, "missing earlier expiry")
    peer = anchored(other) if other else []
    caps = own if late else own + peer

    def constraints(rows):
        # Early supports also floor the deferred call, so both sets of caps apply.
        early, deferred = (peer, rows) if late else (rows, peer)
        first = supports(early, deferred)
        second = supports(deferred)
        if first is None or second is None:
            return None
        return first + second if late else first

    lines = constraints(own)
    if lines is None:
        return None, None
    low, high = limits(lines, caps, t)

    def attained(p):
        return constraints(own + [(t, p, p)]) is not None

    gap = None
    grid = [x for x, _, _ in peer[1:]]
    if grid and min(grid) <= t <= max(grid):
        front, back = (peer, own) if late else (own, peer)
        gap = limits(supports(back), back, t)[0] - limits(supports(front), front, t)[1]
    return (low, high, attained(low), attained(high)), gap


def bounds(quotes, target):
    """Single-expiry infimum, supremum and attainment in normalized calls."""
    return project(quotes, target)[0]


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


def forward(peers):
    f = sorted(Q(p["forward_usd"]) for p in peers)[2]
    require(f > 0 and all(abs(Q(p["forward_usd"]) / f - 1) <= Q(1, 1000)
                          for p in peers), "training forward")
    return f


def evaluate(row, peers, other=None):
    require(len(peers) == 4, "need four retained strikes")
    f = forward(peers)

    def quote(p, basis=f):
        x = Q(p["strike_usd"]) / basis
        q = p["coin_per_base"]
        bid, ask = Q(q["bid"]), Q(q["ask"])
        require(0 < bid <= ask and p["right"] in ("C", "P"), "invalid option")
        shift = 1 - x if p["right"] == "P" else Q(0)
        return x, bid + shift, ask + shift

    target = Q(row["strike_usd"]) / f
    extra = {}
    cross = []
    late = False
    if other is not None:
        require(len(other) == 5, "other expiry grid")
        require(all((p["cutoff_us"], p["base"], p["expiry_ms"]) ==
                    (row["cutoff_us"], row["base"], row["expiry_ms"]) for p in peers), "peers")
        expiry = other[0]["expiry_ms"]
        require(expiry != row["expiry_ms"] and all(
            (p["cutoff_us"], p["base"], p["expiry_ms"]) ==
            (row["cutoff_us"], row["base"], expiry) for p in other), "expiry pair")
        g = forward(other)
        late = row["expiry_ms"] > expiry
        cross = [quote(p, g) for p in other]
        extra = dict(other_forward_usd=str(g), other_expiry_ms=expiry, target_is_later=late)
    interval, gap = project([quote(p) for p in peers], target, cross, late=late)
    if other is not None:
        extra["independent_gap"] = None if gap is None else str(gap)
    v = row["valuation"]
    require(float(f) == v["training_forward_usd"] and v["premium_unit"] == "UNIT/base", "basis")
    stress = v["stressed"]
    out = dict(forward_usd=str(f), model_class=stress["class"], **extra)
    if interval is None:
        return dict(out, relation="infeasible_training")
    _, bid, ask = quote(row)
    lo, hi, lc, hc = interval
    shift = 1 - target if row["right"] == "P" else Q(0)
    premium = lo - shift, hi - shift, lc, hc
    return dict(out, low=str(premium[0]), high=str(premium[1]), low_closed=lc, high_closed=hc,
                relation=relation(interval, bid, ask),
                stress_range=relation(premium, Q(str(stress["low"])), Q(str(stress["high"]))))


def report(folder, pin, *, calendar=False):
    rows = read_verified(folder, pin)
    groups = defaultdict(list)
    pairs = defaultdict(set)
    for r in rows:
        require(r["quote"] == "USD" and r["base"] == r["settlement"] in ("BTC", "ETH")
                and r["venue"] == "deribit", "unsupported contract")
        groups[r["cutoff_us"], r["base"], r["expiry_ms"]].append(r)
        pairs[r["cutoff_us"], r["base"]].add(r["expiry_ms"])
    results = []
    for (cut, asset, expiry), block in groups.items():
        other = None
        if calendar:
            pair = pairs[cut, asset]
            require(len(pair) == 2, "need two expiries")
            end, = pair - {expiry}
            other = groups[cut, asset, end]
        require(len(block) == len({r["strike_usd"] for r in block}) == 5, "strike grid")
        for r in block:
            item = dict(cutoff_us=r["cutoff_us"], symbol=r["symbol"], status=r["status"])
            if r["status"] == "valued":
                item.update(evaluate(r, [p for p in block if p is not r], other))
            else:
                require(r["status"] in ("excluded", "rejected"), "unknown status")
                item["reason"] = r["reason"]
            results.append(item)
    results.sort(key=lambda r: (r["cutoff_us"], r["symbol"]))
    schema = "fq.inverse.calendar_bounds.v1" if calendar else "fq.inverse.strike_bounds.v1"
    return dict(schema=schema, research_only=True, premium_unit="UNIT/base",
                source_manifest_sha256=pin, rows=results)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("folder", type=Path)
    cli.add_argument("manifest_sha256")
    cli.add_argument("output", type=Path)
    cli.add_argument("--calendar", action="store_true", help="require ordered normalized calls")
    args = cli.parse_args()
    data = encode(report(args.folder, args.manifest_sha256, calendar=args.calendar))
    with args.output.open("xb") as dest:
        dest.write(data)
