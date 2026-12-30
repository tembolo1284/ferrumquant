# Joint calendar bounds for two expiries

    python3 -B scripts/option_bounds.py EXPORT_DIR MANIFEST_SHA256 OUTPUT.json --calendar

Use a fresh output path outside Git. The default still produces the Batch 25
report. The opt-in fq.inverse.calendar_bounds.v1 report uses the same manifest,
cutoff and symbol keys, statuses, rational premiums and closure flags as
[the strike report](crypto-strike-bounds.md).

Pair the two expiries by asset and cutoff. Remove the target before taking
the upper median forward of the four remaining quotes. Use all five raw
quotes and a separate median forward for the other expiry. A rejected
model valuation does not remove a raw quote. Convert puts by parity using
each expiry's own x = K/F. Under deterministic carry, require the early
normalized call to be at most the deferred call at every common x.

## Construction

A support through an early bid must clear both sets of ask caps from
below. A deferred support only needs to clear the deferred asks. This
is necessary by convexity and ordering. It suffices because the maximum
of zero and the early lines gives an early curve. Adding the deferred
lines to that maximum gives an ordered deferred curve. Enforce the
zero-strike anchor, slope limits and declining positive tails on both.

For an early target use early supports and both sets of caps. For a late
target use both sets of supports and only deferred caps. Apply the strike
projection and retest each endpoint as a locked quote on its own expiry.
An infeasible pair returns infeasible_training without prices.

The extra fields record other_expiry_ms, other_forward_usd, target_is_later
and independent_gap. At the omitted K/F, the gap is the independent late
infimum minus the independent early supremum in normalized call units.
A positive gap guarantees separation there even before coupling. A negative
gap allows a crossing among independent curves. It can coexist with an
ordered pair. The gap is null for infeasible pairs or outside the opposite
grid. Each target admits its own pair of curves.

## Two-minute panel

All 288 intervals and 576 closure flags matched Batch 25. All observed
spreads and stressed ranges were contained. The smallest independent gap
was 0.02974647 UNIT/base. All 192 endpoints stayed excluded. The 68 Rich
or Cheap labels remain model dependent. These overlapping cutoffs do not
establish executable arbitrage or future returns. Market validation remains open.
