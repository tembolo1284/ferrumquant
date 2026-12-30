# Simultaneous option quote robustness

    python3 -B scripts/quote_robustness.py EXPORT_DIR MANIFEST_SHA256 OUTPUT.json --verify

Use the pinned Batch 24 export and a fresh output path outside Git. The
fq.inverse.quote_robustness.v1 report groups by cutoff and base. Both expiry
and forward arrays run from early to late. Include all five strikes per
expiry, even endpoints and rejected model valuations. Fix each median
forward before testing prices. Use normalized UNIT/base calls at K/F with
put parity and deterministic carry as in crypto-calendar-bounds.md.

## Interpretation

- some means at least one selection in the ten spreads fits an ordered
  pair of convex curves. midpoints checks the joint midpoint vector.
- all_prices means every simultaneous price selection fits. Each selection
  may use a different pair. The test uses no fitted model prices.
- radius is the supremum of r for which every selection within r times
  each quote's half-spread of its midpoint fits. Read it with Fraction.
  One covers the displayed spreads if closed. Zero allows only midpoints.
  Null means infeasible midpoints or, with feasible midpoints, all prices
  are locked and the radius is unbounded.
- closed says whether the limit itself works. binding names one limiting
  inequality, breaking ties lexicographically. Set high to its upper price
  and all others to their lower prices. A floor has no high. The caps list
  identifies the lower prices in the constraint, with @0 the fixed anchor.

## Why the limit is exact

Use the Batch 26 support conditions with prices locked. A call at x must
cover intrinsic. Its value cannot exceed any applicable cap at y plus
max(0, y-x), or any chord of caps bracketing x. Early supports use both
expiries, deferred supports only their own. Skip self comparisons.

Each inequality has at most one price on the high side. Its worst slack
is midpoint slack minus r times the sum of half-spreads weighted by absolute
coefficients. Take the least ratio of slack to positive cost. At equality,
check the all-low vector and each single-high vector with strict positive
tail rules. These cover every bid support at its most restrictive caps.
With --verify, also enumerate all 1024 corners at scale one and at each
finite limit, then test a failing vector 1e-9 half-spreads beyond it.

All 48 historical groups passed at scale one. March strike convexity
limited every group. Minimum radii were 1.647590 for BTC and 1.875000 for
ETH. The two-minute panel overlaps. This measures price shape at fixed
forwards. It gives no evidence of fills or future returns. Market validation
remains open.
