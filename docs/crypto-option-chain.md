# Single-expiry option chains

Run `cargo run --locked -p fq-crypto --example crypto_option_chain`.

`calibrate_option_chain` verifies one forward snapshot and shares its expiry
market across all rows. Every observation must pass the Batch 11 input
checks, including rows excluded from the smile. Use one pair and expiry,
unique instrument IDs and at least two distinct strikes. Repeated strike
and kind fail. Both rights may coexist. Strike equality uses exact positive
f64 values. Normalize venue ticks upstream.

Rows sort by strike with calls first. At paired strikes select the put below
the forward and the call otherwise. A lone quote supplies its strike.
Selection is fixed for all three sides. No substitution follows a failed IV.
Rows retain the original evidence and all outcomes for replay.

Divide quote premiums per contract by their own multipliers. For forward F,
strike K and quote discount D, the parity band runs from call bid minus put
ask to call ask minus put bid, less D*(F-K) at both ends. A band missing
zero by more than 1e-10*D*max(F,K) blocks all sides. Midpoint residuals are
diagnostic. An overlapping band alone does not guarantee a joint fit.

For each side convert puts to calls by adding D*(F-K). Start at (0,D*F).
Adjacent price slopes divided by D must lie in [-1,0] and never decrease,
with tolerance 1e-10. A positive last price above 1e-10*D*F requires a
negative last slope. Each selected IV must be Solved. Minimum and failed
outcomes stay visible and block that side. A valid side also passes VolSmile
checks on repriced nodes. Its smile interpolates discounted call prices
inside the grid only. Inspect issues before consuming results.

These diagnostics omit smoothing, spread optimization, wings, calendar
checks and execution costs. The synthetic mixed-unit example has midpoint
calls of 20, 10 and 4 USD/BTC at strikes 80, 100 and 130.
