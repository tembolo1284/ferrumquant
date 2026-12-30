# Inverse option basis stability

Build with cargo build -p fq-crypto --locked --release --example crypto_strike_holdout.
Run python3 scripts/inverse_panel.py ARCHIVE EXE OUTPUT using the Deribit
options_chain prefix from 2024-01-01, that executable and a new directory.

Use the Batch 18 contract and selection rules at five-second intervals
through 120 seconds UTC after midnight. Process complete lines in arrival
order with a 320 MB decoded cap. Finalize only after a strictly later
arrival. Missing or invalid updates cannot restore a prior book. Count
eligible observations at every covered cutoff. Emit only complete groups
of ten quotes per asset. Missing groups and uncovered cutoffs reduce coverage.

The first ten seconds reproduce Batch 20. Exclude them from the later
statistics. For each interior target, remove its strike before computing
the forward or fitting. Edges need extrapolation and stay unscored.
Keep linear, fixed and selected scores, and retain failures. Count spread
hits inclusively and scale midpoint errors as in crypto-strike-holdout.md.
Low and high mean training K/F below 0.96 and above 1.04 respectively.
Fresh means a symbol and source timestamp first seen among selected
observations, including the first two cuts. Changed means the bid or ask
differs from that symbol at the immediately preceding cutoff. A new
timestamp can carry exactly the same spread.

In --panel mode, reuse only the previous five-second winner for the same
omitted symbol and mode. No gap filling. refit_prior_basis checks strict
time order, pairs, ordered expiries, modes and floors. Use current quotes,
wings and grid. Refit all weights and recheck calendars. No prior prices
or weights carry over. A switch means a different winning combination of
the two expiry bases. Count transitions between successful selections,
including the first later observation against its ten-second predecessor.
Compare current and lagged scores only where both succeed. Lag failures
remain separate. This measures interpolation with lagged basis choices.
It uses contemporaneous training quotes and does not measure future returns.
Overlapping books, a fixed menu and one short interval limit inference.
Premium comparisons are normalized per base. They establish neither
executable liquidity nor a USD profit. Currency and settlement rules stand.
