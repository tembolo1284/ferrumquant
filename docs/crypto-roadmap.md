# Crypto coverage and remaining depth

Assessment: 2026-12-21. Current code provides a working vanilla analytics core.
Parity with FerrumQuant's existing rates/FX breadth still needs several major
workstreams. Passing tests establish specific behavior, not completeness across
all crypto contracts, venues, or protocols. File count is not a completion metric.

| Area | Working coverage | Remaining depth |
| --- | --- | --- |
| Spot | Valuation, explicit currency conversion, cost estimates | Venue fee/currency schedules, broader market-data adapters |
| Dated futures | Basis/annualization, financing benchmarks, linear/inverse P&L | Full cashflow/variation-margin and settlement conventions, calibrated financing curves |
| Perpetuals | Linear/inverse P&L, signed funding payments, constant-input carry scenarios | Actual funding schedules/caps, historical and forecast term structures, venue-specific marks |
| European options | Quote/base payoff, Black-76, IV, delta/gamma/vega | Theta/rho, broader exercise/settlement timing, additional model benchmarks |
| Volatility | Checked smiles and bounded multi-expiry grids | Bid/ask-aware calibration, smooth skew/term structure, wing policy, dynamic smile risk |
| Portfolio risk | Quote valuation, multi-expiry books, spot/vol/rate scenarios | Multi-asset/currency aggregation, bucketed risk, P&L explain, margin/collateral analytics |
| Swaps/exotics | Reusable rates, FX, commodity and GPU numerics | Crypto funding/TRS contracts, Asian/barrier/lookback/digital adapters and product validation |
| Structured/DeFi | Instrument and payoff building blocks | Package cashflows, protocol-specific economics, liquidity/oracle assumptions and versioned adapters |

## Next release gates

1. Market calibration: pinned BTC/ETH/SOL datasets; quote cleaning and stale/gap
   handling; options/forward/financing fits with unit conventions and diagnostics.
2. Risk/lifecycle depth: theta/rho and buckets, cashflows and reconciliation,
   collateral/margin calculations with authority in riskrt and evidence in Pauli.
3. Breadth: selected funding/total-return swaps and crypto exotics, reusing the
   existing numerics with independent reference values and convergence studies.
4. Consumption and validation: Python bindings, Dirac/Ferrumdesk adapters,
   cross-library/venue-reference checks, deterministic replay and integration tests.

A first core-product release should define a finite product/account universe
and require reproducible market examples, independent numerical checks, stable
risk units, model provenance and product-specific integration evidence. Strategy
quality remains a separate Dirac research gate. Venue capability is a separate
Pauli/account decision; pricing support alone does not establish execution support.

The core is useful now for synthetic and controlled research. Reaching the
thoroughness of the existing fixed-income layer is more than one additional
batch. Smooth calibration, lifecycle/risk depth, and advanced products are
substantial phases. DeFi and exchange-specific coverage remain ongoing work.
