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

Queries stay within observed strikes. Prices can exist beyond the IV
search cap, in which case inversion and valuation can fail. Greeks freeze
the resolved IV. Wings, calendar calibration and refitted risk remain open.
