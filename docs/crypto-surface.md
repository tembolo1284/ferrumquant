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

## Calibration from option chains

For opt-in search after calibration, see [basis selection](crypto-surface-basis.md).

Run `cargo run -p fq-crypto --example crypto_surface_fit --locked` or
`bash scripts/check_crypto.sh` for the full crypto checks.

`fit_option_surface` requires at least two increasing expiries with unique
option IDs, one identical forward calibration and one IV cap. Each chain
is replayed, including its own zero-bid policy. Supply a basis per expiry
and at least two strictly increasing positive finite K/F coordinates.
The caller owns grid resolution. Strike limits apply to represented K=x*F.
Wings default to Reject on both sides of every expiry.

PerExpiry fits each smile separately. Shared stacks all scaled residuals
and fits one vector of three nonnegative weights summing to one. Both use
the existing floored half-spread objective on original premiums. In Shared,
every quote contributes once and conditioning is checked on the pooled
system. Rows retain individual RMS, spread misses, policies and evidence.
Replay a shared result with all its inputs and the same mode.

At each grid point the fit records strike, region, IV and C/(DF*F).
Calendar gaps are later minus earlier at fixed K/F. A crossing beyond
1e-10 returns both expiries, coordinate and normalized calls. Neither
mode repairs crossings or switches modes. Raw and repriced grids pass
shape checks. Normalized repricing tolerance is 1e-10 and knot IV must
round trip within 1e-8 times max(1, IV).

Use fit.surface() for books. The returned grid interpolates normalized
calls linearly. Original smooth smiles can differ between grid nodes.
Calendar checks cover the grid and its linear interpolation. They do
not certify the continuous mixture curves between samples. Off-grid IV
can still exceed the bracket. Greeks freeze IV as before.

Synthetic half-year and one-year forwards are 125 and 100. The half-year
discount is sqrt(0.8) from log discount interpolation. ATM calls fall
from 11.656343 to 10.497172 USD/BTC in PerExpiry while normalized calls
increase by 0.02695715. Market validation remains open.

Reference for calendar and butterfly conditions:
Gatheral and Jacquier, *Arbitrage-free SVI volatility surfaces*,
https://arxiv.org/abs/1204.0646 (Section 2). This implementation uses a bounded
normalized call-price grid; SVI/SSVI calibration remains a later step.
