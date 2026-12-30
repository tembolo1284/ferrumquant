# Held-out strike interpolation

Run cargo run -p fq-crypto --locked --example crypto_strike_holdout for
synthetic recovery. Append -- /path/to/snapshot.txt for the external
Batch 18 sample described in crypto-inverse-replay.md.
SHA256 4652f5713c60c44cc53a99e41d44623c05e68196bd1691fb45613cfba5a40f9f

Keep the archived universe fixed. For each asset and cutoff, omit one
interior strike at one expiry. Remove both rights before deriving the
upper median forward, checking training dispersion, rebuilding chains,
fitting weights and searching the Batch 19 menu. The other expiry stays
intact. Normalize the target with the training forward. Its own forward,
mark and published IVs have no role. Check target timestamps in microseconds.
Only bid and ask provide the comparison premium.

Use score_unseen_strike on a fit built without the target. The caller
owns upstream input independence. The scorer rejects training IDs,
same-expiry strike matches, extrapolation, invalid midpoint IVs and
calendar crossings at the target K/F across fitted smiles. This adds
a point check to the original grid, without a continuous guarantee.
Compare smooth prices with linear interpolation of midpoint call
prices, using parity for puts. Predictions retain quote and settlement
PV for one contract. Errors use quote per base, in UNIT for this replay.
Divide model minus midpoint by max(half spread, 0.0001) here.

Each score gives cutoff, asset, symbol, mode, training forward, K/F,
bid, ask, then fitted price, scaled error and inclusive hit for linear,
fixed and selected. Last come winner index, trials, failed trials and
selected IV. Edge and reject records stay visible. Never retry selection
using the omitted premium or replace a failed forecast with another fit.

## Archived results

Of 40 rows, 16 endpoints require wings. All 24 interior targets scored
under both modes. Each entry gives hits out of 24 and scaled RMS.

| Weights | Linear | Fixed | Selected |
| --- | --- | --- | --- |
| Per expiry | 0 / 10.8460 | 5 / 3.8085 | 17 / 1.0781 |
| Shared | 0 / 10.8460 | 0 / 14.0597 | 16 / 1.0852 |

The modes use the same targets. The two cutoffs are five seconds apart,
training sets overlap and the menu has already been examined on this
sample. These numbers describe interpolation on selected strikes.
Independent dates, execution costs and hedge performance remain open.
