# Single-expiry strike bounds

Run from the repository root with the trusted Batch 24 manifest SHA256
from the publication receipt. Use a new output file outside Git.

    python3 -B scripts/option_bounds.py EXPORT_DIR MANIFEST_SHA256 OUTPUT.json

The input is the verified fq.inverse.relative.v1 bundle described in
crypto-option-research.md. Join the separate fq.inverse.strike_bounds.v1
report by source manifest hash, cutoff_us and symbol. Keep excluded and
rejected rows. Status is copied from the source. For a valued row, relation
compares the observed bid and ask to the feasible interval. Both sides can
be contained, the ranges can have partial overlap, or the observed spread
can be entirely below or above the interval. Infeasible training quotes
produce infeasible_training with no bounds.

## Construction

Omit the target before finding the upper median forward F of the other four
quotes at that expiry. Set x = K/F. Convert puts to calls by adding 1 - x.
Use exact fractions of the exported decimal strings. Anchor C(0) = 1 and
require nonnegative convex calls with slopes in [-1,0]. Require a declining
tail while the call is positive so it can reach zero. This checks price
shape only. Zero prices can be feasible without a solved IV.

For each bid b at x, find slopes s in [-1,0] such that b + s(y - x)
is at most the ask at every y. An admissible curve supplies such a line
by lowering a supporting line to b. Conversely the maximum of zero and
one line per bid is a feasible curve. Positive bids need a strictly negative
slope. Otherwise a flat positive tail could persist forever.

At the omitted strike t, take each line's lowest possible value and then
the maximum with zero for the lower bound. A line through t can be raised
until it touches an ask. Its greatest possible height is bounded by each
ask with the slope limits and each chord of asks bracketing t. These
conditions suffice because they make the lower and upper slope constraints
overlap. Taking the maximum of that line and a feasible curve preserves
all the retained quotes. To test attainment, insert each bound as a locked
quote and recheck the slopes. Mixing with a feasible declining curve can
approach an open limit.

Convert the bounds back to the original right. Read low, high and
forward_usd with fractions.Fraction. Check low_closed and high_closed
before treating equality as feasible. Premium units are normalized UNIT
per base. The model_class field preserves the stressed Batch 23 label.
The stress_range comparison uses the exported model range against the
original training quotes. It does not shock the quotes again.

## Reading the historical panel

All 288 observed spreads and all 288 stressed model ranges fit inside
their respective intervals. The median interval width was 14.29 quoted
spreads. All 68 observations labelled Rich or Cheap after stress were
compatible with the neighbouring quotes under these assumptions.

Each target, model price and endpoint is checked separately. A different
feasible curve may witness each price. No common calibration, calendar
consistency, future return, liquidity or executable arbitrage follows.
Cutoffs overlap and the sample spans only two minutes. Market validation
remains open. Dirac owns strategy research.
