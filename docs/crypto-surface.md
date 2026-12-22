# Multi-expiry surfaces and scenarios

`MarketStrip` binds one pair, spot price, and as-of to increasing expiry quotes.
Forwards and quote discount factors interpolate logarithmically. Maturity
extrapolation is rejected. Quote-rate shocks hold implied base factors fixed:
F_new = F * spot_multiplier * exp(rate_shift * T),
DF_quote_new = DF_quote * exp(-rate_shift * T).
These are deterministic pricing shocks; exchange perpetual funding is separate.

`VolSurface` takes common positive forward-moneyness nodes x = K/F and at least
two expiry rows of annualized volatility. It works with normalized calls
c = C / (DF_quote * F), computed using a unit-forward Black model.

Each row checks intrinsic/upper bounds, ordered strikes, call-spread slopes and
convexity, including the known zero-strike boundary (x=0,c=1). A positive flat
right tail is rejected. Calendar ordering compares normalized calls at the SAME
x, not raw cash premiums at fixed strikes. Decreasing annualized volatility can
still pass when total variance increases. Numerical constraint tolerance is 1e-10.
The single-expiry `VolSmile` now uses these strengthened normalized row checks.

Inside the supplied rectangle, calls interpolate linearly in x and elapsed
maturity. IV is then recovered with an explicit search bracket. This preserves
the checked price-grid shape and calendar order under deterministic-carry
assumptions. It does not fit a smooth SVI/SSVI model or provide unobserved wings.
Maturity/strike extrapolation, negative volatility floors, and bracket expansion
are rejected. Endpoint coordinate roundoff within 16 machine epsilons relative
to the boundary is clamped; larger out-of-range queries are errors.
Interpolated IV can exceed endpoint IV; the existing smile's
68.3002% interior value between 65% and 60% nodes is therefore expected.

`SurfacePosition` receives its IV from this surface. `value_option_book` supports
multiple expiries for one pair/as-of, retains per-leg values/specification IDs,
and aggregates quote PV plus frozen-IV spot delta/gamma/vega. Base-settled
positions use their quote equivalent before aggregation. Forward Greeks remain
per leg because different maturities have distinct forward risk factors.

`Scenario` applies a spot multiplier, quote-rate shift and absolute volatility
shift. Each scenario starts independently from the same base snapshot. Surfaces
are rebuilt and rechecked after each shock. Duplicate names and unsupported
shocks are errors; the caller receives a complete result vector or an error.

Scenario dynamics preserve normalized forward-moneyness coordinates. This
differs from the frozen-IV Greeks shown in valuation reports. Scenario changes
are same-time PV differences, excluding premiums paid, fees, realized funding,
collateral movements, and time roll. They are not accounting P&L postings.

All inputs and derived results are analytical. Maxwell supplies market-data
validity, Dirac retains dataset/model provenance, riskrt enforces exact limits
and reservations, and Pauli supplies execution/settlement evidence. A usable
surface does not establish venue/account eligibility or approve an order.

Run `bash scripts/check_crypto.sh` for the crypto tests and all five examples.

Reference for calendar and butterfly conditions:
Gatheral and Jacquier, *Arbitrage-free SVI volatility surfaces*,
https://arxiv.org/abs/1204.0646 (Section 2). This implementation uses a bounded
normalized call-price grid; SVI/SSVI calibration remains a later step.
