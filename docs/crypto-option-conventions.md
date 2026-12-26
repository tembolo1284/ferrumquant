# Option values and risk units

Multipliers are BASE units per contract for both option settlement styles.
This differs from the quote-unit multiplier of an inverse futures contract.
Signed contract counts are applied exactly once. Values are analytical f64
outputs; authoritative fee/quantity rounding stays at the exact boundary.

For quote-settled calls, expiry payoff is units * max(S_T - K, 0).
For base-settled calls, divide that quote payoff by the same S_T fixing.
Puts replace S_T - K with K - S_T. The base PV conversion V_B = V_Q / S
uses current spot, whereas the terminal payoff uses expiry spot. Using K
or current spot in the expiry denominator changes the payoff.

With deterministic financing factors held fixed, write a = F / S. Quote spot
delta is quote forward delta * a; quote spot gamma is forward gamma * a^2.
All price derivatives are per +1 absolute price unit, not per 1% price move.
Vega is per +1.0 absolute volatility; divide by 100 for one volatility point.

Base-valued spot sensitivities differentiate the complete quotient:

```text
delta_B = (delta_Q - V_Q / S) / S
gamma_B = (gamma_Q - 2 * delta_Q / S + 2 * V_Q / S^2) / S
vega_B  = vega_Q / S
```

These are derivatives of PV in the named currency. They are not an exchange's
margin delta or an automatically executable hedge amount. Collateral and the
whole portfolio affect hedging decisions. No native-currency Greeks are mixed
into quote-currency portfolio risk.

Delta/gamma/vega freeze volatility. Smile valuation freezes the resolved strike
volatility. Calibrated skew dynamics and sticky-delta risk remain separate.
At zero volatility/ATM the derivative is not unique; the inherited core
intrinsic pricing branch returns zero delta at that kink.

## Theta and financing-rate risk

`OptionMarket::risk(option, volatility, signed_contracts)` returns the existing
`OptionValuation` plus quote/native `CarryGreeks`. This differential-risk API
requires strictly positive volatility and representable positive standard
deviation. Existing `value` and `payoff` keep their zero-volatility behavior.

Effective continuously-compounded zero rates at each expiry are:

```text
rb = -ln(DF_base) / T
rq = -ln(DF_quote) / T
F  = S * exp((rq - rb) * T)
```

They reproduce the input factors at this maturity. When forwards are observed,
the implied base rate is a pricing coordinate, not an obtainable lending offer.
Negative effective rates are supported. No stablecoin rate equivalence is used.

Theta measures change per elapsed ACT/365F year, holding spot, annualized IV
and these effective flat rates fixed. Expiry remains fixed. It includes both
time-value decay and carry/discount evolution. It is not a frozen-forward or
frozen-discount theta. Divide by 365 for a first-order daily estimate.

Rhos are derivatives per +1.0 annual rate fraction. A +1 bp first-order estimate
multiplies rho by 0.0001. Each rate changes the forward consistently; quote-rate
rho also changes quote discounting. These are NOT perpetual funding-rate shocks.

With `V` the quote PV, `D_F` its quote forward delta and `vega` per +1.0 vol:

```text
base_rho  = -T * F * D_F
quote_rho =  T * (F * D_F - V)
theta     = rq * V - (rq - rb) * F * D_F - sigma * vega / (2 * T)
```

Signed quantities and base-unit multipliers are already included in these
values. For base settlement, divide each of these three sensitivities by the
current spot because spot is fixed under the specified time/rate derivatives.
This does not change the quotient rule required for native spot delta/gamma.

`theta_per_day`, `base_rho_per_bp` and `quote_rho_per_bp` convert display units.
They remain local first-order estimates. A finite day roll or rate shock can
differ because of curvature, expiry proximity and changing market inputs.

## Multi-expiry risk books

`risk_option_book(surface, positions)` supports one pair, spot and as-of. It
resolves each leg's IV once, then freezes it while computing differential risk.
All portfolio totals use quote PV and quote sensitivities. Each leg retains its
native settlement values/risk, identity and specification version. Unsupported
strikes, expiries, pairs or zero-IV differential risk return errors.

Expiry buckets are sorted and reconcile to portfolio totals. Bucket rhos
shift effective rates at the option maturities; their sum represents parallel
shifts across those maturities with resolved IVs fixed. They are not sensitivities
to deposit/futures calibration quotes or interpolated curve-node bumps. Those
require a specified curve parameterization and calibration Jacobian.

Book theta sums per-leg flat-carry decay. It does not roll the market strip or
volatility surface. Existing `run_scenarios` rebuilds and requeries the surface
under sticky forward moneyness, so its repricing can differ from frozen-IV risk.
No native currency amounts are silently added to quote totals.

## Validation and scope

Run `bash scripts/check_crypto.sh`, including `crypto_option_risk`. Tests cover
independent spot-form Garman-Kohlhagen reference values, call/put risk parity,
signed scaling, native conversion, rate/time price bumps, negative rates,
expiry buckets, invalid inputs, overflow and repeatability. The reference
constants were evaluated with Python `math.erfc`, independently of the Rust
Black implementation. This is not a cross-library certification.

Margin, collateral, fees, cash posting, calibrated curve/smile dynamics and
whole-account hedge decisions remain separate. Calendar theta is not a forecast
of trading P&L. Crypto swaps, exotics and lifecycle adapters remain further work.

OptionMarket handles strictly positive time to expiry. At expiry use `payoff`
for economic value and venue-specific evidence for exercise/accounting. Some
venues settle through an intermediate futures position; a cash-equivalent
payoff alone does not describe the resulting accounting event sequence.

Convention references (not claims of account/product eligibility):

- https://support.deribit.com/hc/en-us/articles/31424939096093-Inverse-Options
- https://support.deribit.com/hc/en-us/articles/31424932728093-Linear-USDC-Options
- https://github.com/lballabio/QuantLib/blob/master/ql/pricingengines/blackcalculator.hpp
