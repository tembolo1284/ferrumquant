# European premium observations and IV evidence

Run `cargo run --locked -p fq-crypto --example crypto_option_quotes`.
Each call to `calibrate_option_quote` covers one versioned European option.
The caller supplies the registry specification and a two-sided observation.
IDs and versions must match. Source and receipt times use the forward fit's
snapshot and both age limits. The fit is rebuilt and compared before using
its bounded strip. Retain the report for replay with the same solver version.

Both sides use one currency and unit. Per-base premiums multiply by base
units per contract once. Base currency then converts at snapshot spot,
independently of settlement. No stablecoin substitution applies. A positive
locked market is valid. Zero asks always fail. Allow a zero bid only when
the feed means a genuine zero. Missing sides require upstream handling.

Inspect each outcome even when the function succeeds. For discounted
multiplier D, bounds in quote currency per contract are

- Call [D max(F-K,0), D F)
- Put [D max(K-F,0), D K)

BelowIntrinsic and AtOrAboveUpper retain out-of-range evidence. SearchLimit
means the explicit IV bracket failed. Minimum means zero at solver precision.
Solved records annual fractional IV. Both successful outcomes retain model
minus input in quote per contract, limited to 1e-10 times the upper bound.
Bounds use represented prices. Arithmetic errors, collapsed spreads and other
solver errors reject the report. No clipping or automatic cap expansion occurs.

The synthetic fixture uses F=K=100, T=1, DF=0.8 and multiplier 0.25.
Premium is 20 * erf(vol / (2 * sqrt(2))). Inverting the premium midpoint
gives 0.67848971191531 for side IVs 0.2 and 1.2. A cap of 0.9 leaves the
ask unsolved. These are single-option diagnostics. Smile fitting, cross-strike
checks, venue eligibility and trading decisions are outside this calculation.
