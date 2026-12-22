# Crypto financing and explicit funding events

These inputs deepen the existing basis/carry and perpetual analytics. They do
not supply market feeds, certify financing availability or post account cash.
All examples use pinned synthetic data, not today's rates or trade proposals.

## Financing curves

`FinancingCurve` owns a caller-versioned curve ID, currency, UTC Unix millisecond
as-of and strictly increasing zero-rate nodes. Rates are annual fractions:
`0.08` means 8% per ACT/365F year. Maturities include intraday fractions.

| Convention | Accumulation to a node | Discount factor |
| --- | --- | --- |
| Simple | `1 + r * T` | `1 / (1 + r * T)` |
| Continuous | `exp(r * T)` | `exp(-r * T)` |

These are zero rates from as-of, not successive interval rates. Between nodes,
including the implicit as-of node `(t=0, DF=1)`, log discount factors interpolate
linearly. Forwards use discount-factor ratios. No extrapolation is allowed.
Negative rates are valid when factors remain positive and representable.
`interest` excludes principal and uses `expm1` to retain small-rate precision.

Borrowing and lending curves are separate caller inputs; no symmetric rate,
stablecoin parity, hourly billing, credit limit or withdrawal availability is
assumed. `financed_carry` takes base lending and quote borrowing at the spot's
same as-of and resolves `CarryFactors`. Its `S * DF_base / DF_quote` is a
deterministic financing benchmark. An option-implied base factor does not
establish obtainable lending yield. Lending credit, lockup, default, fees and
interim margin funding still require separate analysis.

## Discrete funding

`FundingEvent` supplies an event ID, payment timestamp, full-event `FundingRate`,
eligible signed contract count and prescribed notional price. Positive rates
mean longs pay shorts; positive output money means received by the holder.
Linear payments settle in quote currency; inverse payments settle in base.
Contract multipliers apply once. Zero eligible contracts explicitly means no
payment. The schedule never infers eligibility from a trade timestamp.

The event rate is already normalized to that entire payment event. Its
`reference_period_ms` records the input rate period; it does not trigger another
rescaling by spacing between events. If a feed quotes an eight-hour equivalent
for an hourly event, an adapter must normalize it according to that venue's
rules before constructing the event. Caps, dampers and changes in settlement
frequency belong in that adapter. No universal eight-hour clock is generated.

Events for one specification have unique IDs and strictly increasing payment
times. Queries select `(start_exclusive, end_inclusive]` without prorating.
Adjacent windows therefore partition supplied events. An empty result does not
prove there were no venue payments: callers must establish dataset completeness.
Multiple account subpositions at one event must be aggregated before input;
separate corrections/receipts belong in the accounting/reconciliation layer.

Rate evidence may not postdate the schedule snapshot. At/before snapshot time,
events must be labeled `Realized`; future events must be `Announced` or
`Forecast`. A historical rate may be observed/corrected after payment. These
labels and supplied position/price evidence do not prove account settlement.
Freshness, source provenance and absence of lookahead in positions/prices remain
the caller's responsibility; the API checks the supplied rate evidence time.

## Funding reports

`value_funding` requires a same-as-of discount curve in settlement currency.
It reports historical recomputed amounts, announced future amounts/PV, forecast
future amounts/PV, and their future PV sum. Historical amounts are neither
discounted nor included in future PV. Each line retains event assumptions;
historical lines have no discount factor or present value.

The report is conditional on joint rate, position and notional-price inputs.
Products of separate expectations, and reciprocals of expected prices for
inverse contracts, do not generally give expected cashflows. This is not a
stochastic perpetual fair-value model. Premium, trading P&L, fees, reinvestment,
liquidation, collateral, actual account cash and time-roll risk are separate.
Do not replace a terminal carry-report funding number with discounted funding
PV without first aligning valuation dates and financing/reinvestment assumptions.

Funding rules differ. Bybit describes event-time eligibility and linear/inverse
notionals; Deribit describes continuous accrual with separate cash-settlement
timing. This discrete schedule is not a Deribit continuous-accrual adapter.
Recheck current instrument/account specifications when writing an adapter:

- https://www.bybit.com/en/help-center/article/Funding-fee-calculation
- https://support.deribit.com/hc/en-us/articles/31424939178397-Funding-Specifications

## Validation and next work

Run `bash scripts/check_crypto.sh`. It includes both new examples. Tests cover
published payment arithmetic, independent financing values, timing boundaries,
rate conventions, curve coverage, evidence ordering, currencies, overflow and
consistency with existing carry reports. They do not certify live venue support.

The next depth targets are real-data curve calibration and adapters, margin and
collateral, settlement lifecycle, theta/rho and bucketed risk. Crypto swaps,
exotics, Python bindings and protocol-specific products remain major workstreams.
Exact ledger authority and approvals remain in riskrt; execution/settlement
evidence remains in Pauli; Dirac consumes these analytics for research.
