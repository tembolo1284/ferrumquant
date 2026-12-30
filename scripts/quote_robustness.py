"""Joint price feasibility and exact spread robustness for two expiries."""
import argparse
from collections import defaultdict
from fractions import Fraction as Q
from itertools import product
from pathlib import Path

from option_bounds import anchored, forward, normalized, supports
from option_research import encode, read_verified, require


def feasible(quotes, split):
    early, late = anchored(quotes[:split]), anchored(quotes[split:])
    return supports(early, late) is not None and supports(late) is not None


def thresholds(points, split):
    """Yield the radius, constraint, high symbol and low caps at first contact."""
    anchor = ("@0", Q(0), Q(1), Q(0))
    for i, (name, x, p, h) in enumerate(points):
        if h:
            yield (p - max(0, 1 - x)) / h, "floor", "", (name,)
        caps = [anchor] + (points if i < split else points[split:])
        for key, y, a, d in caps:
            if key != name and h + d:
                rule = "calendar" if x == y else "slope"
                yield (a + max(0, y - x) - p) / (h + d), rule, name, (key,)
            if y < x:
                for right, z, b, e in caps:
                    if x < z:
                        w = (z - x) / (z - y)
                        cost = h + w*d + (1-w)*e
                        if cost:
                            slack = w*a + (1-w)*b - p
                            yield slack / cost, "chord", name, (key, right)


def assess(early, late, *, verify=False):
    """Each row is (symbol, K/F, normalized call bid, normalized call ask)."""
    require(early and late, "missing expiry")
    split = len(early)
    names = [row[0] for row in early + late]
    require(all(names) and "@0" not in names and len(set(names)) == len(names), "symbols")
    if verify:
        require(len(names) <= 10, "corner limit")
    quotes = [tuple(map(Q, row[1:])) for row in early + late]
    some = feasible(quotes, split)
    points = [(key, x, (b+a)/2, (a-b)/2) for key, (x, b, a) in zip(names, quotes)]

    def corner(r, high=None):
        rows = []
        for key, x, m, h in points:
            p = m + r*h if key == high else m - r*h
            rows.append((x, p, p))
        return feasible(rows, split)

    mid = corner(0)
    result = dict(some=some, midpoints=mid, all_prices=False,
                  radius=None, closed=None, binding=None)
    if mid:
        limit = min(thresholds(points, split), default=None)
        if limit is None:
            result.update(all_prices=True)
        else:
            r, rule, high, caps = limit
            closed = all(corner(r, key) for key in [None] + names)
            result.update(radius=str(r), closed=closed, all_prices=r > 1 or (r == 1 and closed),
                          binding=dict(rule=rule, high=high or None, caps=list(caps)))
            if verify:
                require(not corner(r + Q(1, 10**9), high), "limit witness")
    if verify:
        def exhaustive(scale):
            choices = [[(x, v, v) for v in (m-scale*h, m+scale*h)] for _, x, m, h in points]
            return sum(feasible(rows, split) for rows in product(*choices)) == 2**len(names)

        require(exhaustive(1) == result["all_prices"], "corner mismatch")
        if result["radius"] is not None:
            require(exhaustive(Q(result["radius"])) == result["closed"], "boundary mismatch")
    return result


def panel(rows, *, verify=False):
    groups = defaultdict(lambda: defaultdict(list))
    for r in rows:
        require(r["quote"] == "USD" and r["base"] == r["settlement"] in ("BTC", "ETH")
                and r["venue"] == "deribit", "unsupported contract")
        groups[r["cutoff_us"], r["base"]][r["expiry_ms"]].append(r)
    require(groups, "empty panel")
    for (cut, asset), pair in sorted(groups.items()):
        require(len(pair) == 2, "expiry pair")
        books, forwards = [], []
        for end in sorted(pair):
            block = pair[end]
            require(len(block) == 5, "strike count")
            f = forward(block)
            forwards.append(str(f))
            books.append([(p["symbol"], *normalized(p, f)) for p in block])
        yield dict(cutoff_us=cut, base=asset, expiry_ms=sorted(pair), forward_usd=forwards,
                   **assess(*books, verify=verify))


def report(folder, pin, *, verify=False):
    rows = read_verified(folder, pin)
    return dict(schema="fq.inverse.quote_robustness.v1", research_only=True,
                source_manifest_sha256=pin, radius_unit="half_spread",
                groups=list(panel(rows, verify=verify)))


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("folder", type=Path)
    cli.add_argument("manifest_sha256")
    cli.add_argument("output", type=Path)
    cli.add_argument("--verify", action="store_true", help="enumerate quoted and limiting corners")
    args = cli.parse_args()
    data = report(args.folder, args.manifest_sha256, verify=args.verify)
    if args.verify:
        groups = data["groups"]
        finite = sum(g["radius"] is not None for g in groups)
        print("Quoted corners", len(groups)*1024, "Boundary corners", finite*1024, "Beyond", finite)
    with args.output.open("xb") as dest:
        dest.write(encode(data))
