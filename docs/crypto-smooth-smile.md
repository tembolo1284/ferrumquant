# Bounded smooth smile, version 1

Run cargo run -p fq-crypto --example crypto_smooth_smile --locked.

The fit replays the retained chain and requires at least three distinct
strikes, a checked midpoint smile and solved midpoints for every row.
Each original put or call counts once, including both at paired strikes.
Bid and ask affect weights even when a side has no usable IV smile.
Inspect the retained side diagnostics separately.

For forward F, choose core and wide annualized volatilities 0 < v < w,
a fractional shift 0 < d < 1 and a positive half-spread floor. Write
L = F(1-d) and H = F(1+d). The ordered component prices are

1. Black(F,v)
2. (Black(L,w) + Black(H,v)) / 2
3. (Black(L,v) + Black(H,w)) / 2

Each term uses the actual option kind, strike, horizon and quote discount.
Each component has mean forward F. Nonnegative weights summing to one
preserve parity and smooth, decreasing, convex calls in exact arithmetic.

Fit only the weights. Minimize the sum of squared (model - mid) / scale
residuals, with scale = max(floor, (ask - bid)/2) in discounted quote units
per base. Locked quotes use the floor. Eliminating the first weight leaves
two variables. Reject a Gram determinant at or below 1e-10 times squared
trace. Use a feasible unconstrained minimum or compare all three closed
edges. Scaled RMS divides total loss by row count before taking the root.
Outside distance is max(bid - model, model - ask, 0) in price units,
without a tolerance. A successful fit may miss spreads.

The synthetic one-year BTC/USD fixture uses F = 100, DF = 0.8 and a
normal-CDF reference with v = 0.20, w = 0.55, d = 0.18 and weights
(0.40, 0.45, 0.15). The held-out K = 115 call is 6.112408 USD/BTC.
The existing linear benchmark gives 6.218563. This fixture checks
recovery inside the chosen model family. Market validation remains open.

Direct queries stay within observed strikes. Prices can exist beyond the IV
search cap, in which case inversion and valuation can fail. Greeks freeze
the resolved IV. Calendar calibration and refitted risk remain open.

## Optional strike wings

Run `cargo run -p fq-crypto --example crypto_smile_wings --locked`.

`fit.with_wings(WingPolicy::MixtureTo(50.0), WingPolicy::Reject)?` permits
only the lower wing down to strike 50. Limits are positive, finite, inclusive
absolute strikes in quote units per base. Each enabled side must strictly
extend its observed endpoint. Reject is the default on each side. The
borrowed view leaves the fit and both grid interpolators unchanged.

Record the fit, limits and region with research results. InRange includes
interpolation and the two observed endpoints. LeftWing and RightWing label
model extrapolations. Neither adds quotes or residuals. For the example,
the observed interval is [70, 140]. Extending to [50, 180] gives discounted
calls of 40.687439 and 1.037379 USD/BTC at the two outer limits.

The same mixture applies on both sides of each join. Each component has
mean F and a smooth call with strike derivative equal to minus the quote
discount factor times the probability of finishing above strike. The
weighted derivative is continuous, nondecreasing and between -DF and zero.
This gives convexity and the usual discounted call bounds in exact arithmetic.
Tests include the zero-strike anchor and both joins.

A limit permits a query without guaranteeing numerical resolution. On wings
reject calls at or outside the intrinsic and upper bounds. A price can
remain available when the IV cap binds or time value is too small to invert.
In either case IV and valuation fail. No automatic limit or cap expansion.
Valuation retains pair, expiry, signed units and native settlement checks.
See [input scenarios](crypto-input-scenarios.md) for spot retranslation.
Tail behavior is a model assumption. Market validation remains open.
