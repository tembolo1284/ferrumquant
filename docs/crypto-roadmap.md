# Crypto coverage and remaining depth

Coverage after Batch 34. The crate provides a working
vanilla analytics core for controlled research. Test counts measure specific
behaviors; they do not establish coverage of every crypto product or venue.
There is no meaningful single completion percentage for an open-ended universe.

| Area | Working coverage | Remaining depth |
| --- | --- | --- |
| Spot | Typed assets/pairs, valuation, explicit same-pair conversion, costs | Reference market datasets, venue fee schedules and adapters |
| Dated futures | Linear/inverse economics, basis/carry, explicit financing benchmarks, anchored forward fits, variation margin with partial closes and reversals, fixed linear cash-and-carry replay | Intraday collateral, detailed settlement conventions, futures-forward convexity |
| Perpetuals | Linear/inverse P&L, discrete funding events and position changes, historical/announced/forecast funding reports | Venue-specific caps/marks and calendars, joint stochastic price/funding valuation |
| European options | Quote/base payoffs, Black-76, IV, spot/forward Greeks, frozen-IV theta/rho, same-pair books, expiry fixings and cashflow PV, held-to-expiry economic P&L | Venue lifecycle, partial closes, additional numerical and market references |
| Volatility | Single-expiry chain diagnostics, checked bid/mid/ask smiles, smooth mixture fit with optional bounded wings and common K/F surface fits with independent or shared weights and recalibrated premium risk | Wider market samples and model comparisons |
| Financing | Currency-specific simple/continuous curves, borrow/lend benchmarks, margin liquidity with delayed receipts and borrowing limits | Credit/default, utilization and actual financing availability |
| Collateral | Direct spot bids, asset haircuts, stressed coverage | Concentration, liquidation depth and collateral release times |
| Market-input risk | Retained source evidence, freshness policy, anchored fits, spot/forward quote buckets, zero-rate anchor buckets and joint input scenarios, option premium buckets | Instrument-quote curve risk, quote-to-hedge mappings |
| Portfolio risk | Multi-expiry same-pair valuation, expiry buckets, joint input/IV scenarios, recalibrated surface scenarios with native PV, retranslation and interaction effects | Cross-pair/currency aggregation, realized P&L explain and correlation scenarios |
| Swaps/exotics | Reusable library and GPU numerical building blocks | Crypto funding/TRS contracts and selected Asian/barrier/lookback/digital products |
| Structured/DeFi | Contract/payoff foundations | Package cashflows, protocol economics, liquidity/oracle models and versioned adapters |

An explicit funding-leg scenario PV is not a complete stochastic perpetual fair
value. A futures quote used as a forward is an identified proxy. An implied base
yield is a pricing coordinate rather than an available lending offer.

## Remaining release gates

1. Market and model validation: reproducible reference datasets and adapters,
   multi-expiry market validation, instrument-quote curve sensitivities, independent numerical
   comparisons and explicit limitations for each supported product convention.
2. Lifecycle and account depth: option position changes, venue-specific cashflows and
   collateral/margin analytics, with limits and reservations owned by riskrt and
   execution/reconciliation evidence owned by Pauli. Pricing does not grant
   account eligibility or execution authority.
3. Product breadth: selected funding and total-return swaps, then prioritized
   crypto exotics with reference values, convergence tests and settlement units.
4. Consumption: crypto Python bindings, versioned Dirac/Ferrumdesk integration,
   exact-amount boundary conversions and deterministic cross-project replay.

For a first core release, define a finite spot/dated/perpetual/European product
universe, required venue conventions and evidence for each of these gates.
Broader fixed-income-style depth will require these substantial workstreams.
Protocol and exchange coverage remains versioned, ongoing work.

Batch 10 closes a bounded market-input research milestone: fit, bucket risk
and joint portfolio revaluation. See `crypto-input-scenarios.md` for the next
session handoff and the distinction between native and quote PV changes.

Batch 11 adds European premium diagnostics in `crypto-option-quotes.md`.
Batch 12 adds single-expiry chain checks in `crypto-option-chain.md`.
Batch 13 adds a bounded smooth fit in `crypto-smooth-smile.md`.
Batch 14 adds independent, opt-in mixture wings in `crypto-smooth-smile.md`.
Batch 15 adds multi-expiry calibration in `crypto-surface.md`.
Batch 16 adds recalibrated option premium risk in crypto-premium-risk.md.
Batch 17 adds joint recalibration in crypto-surface-scenarios.md.
Batch 18 adds inverse IV comparisons and normalized replay in crypto-inverse-replay.md.
Batch 19 adds opt-in finite basis selection in crypto-surface-basis.md.
Batch 20 tests omitted strikes in crypto-strike-holdout.md.
Batch 21 tests basis stability over time in crypto-inverse-panel.md.
Batch 22 compares frozen IV, weight refits and basis reselection in crypto-basis-risk.md.
Batch 23 compares held-out premiums across models and training shocks in crypto-relative-value.md.
Batch 24 exports versioned option research records for Dirac in crypto-option-research.md.
Batch 25 checks feasible held-out prices across neighbouring spreads in crypto-strike-bounds.md.
Batch 26 tests calendar ordering at common K/F in crypto-calendar-bounds.md.
Batch 27 measures simultaneous quote robustness in crypto-quote-robustness.md.
Batch 28 adds offline European cashflows in crypto-option-settlement.md.
Batch 29 covers premiums, fees and event-time translation in crypto-expiry-pnl.md.
Batch 30 adds dated futures cashflows in crypto-variation-margin.md.
Batch 31 adds changing futures positions in crypto-variation-margin.md.
Batch 32 adds offline collateral coverage in crypto-collateral.md.
Batch 33 adds dated margin liquidity scenarios in crypto-margin-liquidity.md.
Batch 34 reconciles dated cash-and-carry legs in crypto-carry-replay.md.
Market validation remains open.

## Later crypto plus FX strategies

The existing FX crate supplies useful forwards/options building blocks. Common
price units and explicit currencies are foundations, not a completed bridge.
Cross-asset strategies still need a shared identity mapping, dated FX conversion
inputs, reporting-currency risk, depeg/basis scenarios and package-level riskrt
checks. USD, USDC, USDT and EUR remain distinct throughout. Strategy research
belongs in Dirac; execution eligibility belongs to the venue/account adapters.
