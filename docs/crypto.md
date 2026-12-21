# Crypto economics

`fq-crypto` supplies analytical instrument economics for Dirac, riskrt, and
Ferrumdesk. Values use checked `f64`; authoritative amounts, ledger postings,
reservations, and approvals remain with riskrt. Venue evidence remains with Pauli.

## Units and identity

- Prices are quote units per base unit.
- Linear multipliers are base units per contract; inverse multipliers are quote
  units per contract. Position inputs are signed contract counts.
- Linear P&L settles in quote currency; inverse P&L settles in base currency.
- Assets, specification versions, and UTC Unix-millisecond timestamps are explicit.
- USD, USDC, and USDT are distinct. Every conversion needs a supplied quote.

`SpotQuote`, `ContractSpec`, `CarryFactors`, `BasisReport`, and `FundingRate`
provide spot valuation, conversion, linear/inverse P&L, financing, gross observed
basis, and explicit funding scenarios. Financing reuses `DiscountCurve` and its
ACT/365F axis, including intraday fractions and existing extrapolation policy.

## Net carry reports

`CashAndCarry` models buying initial inventory q0 and selling a linear derivative.
The supplied base yield makes horizon inventory qT = q0 / DF_base. The hedge is
sized to qT; DF_base = 1 models inventory held without lending. Fractional
analytical contracts are not rounded to venue lot sizes.

`ExecutionCosts` estimates nonnegative fees, half-spread, and slippage in basis
points of absolute notional. `StrategyCosts` supplies separate inputs for the
four executions. Prices should be mid/reference inputs: use zero spread/slippage
where the prices already include those effects. Actual rebates, fee currencies,
and exact rounding require venue evidence and reconciliation.

Reports calculate:

1. Gross P&L = spot/yield P&L + hedge P&L + funding.
2. Financed principal = initial spot purchase + entry costs.
3. Financing cost = principal * (1 / DF_quote - 1).
4. Net P&L = gross P&L - entry costs - exit costs - financing cost.
5. Simple annualized net return = net P&L / principal / ACT/365F horizon.

Annualization is a comparison metric, not an equity/margin return or a promise
of repeatable yield. Interim margin/collateral funding, liquidation, borrow
availability/default, lot rounding, and execution timing are outside this model.

A dated report assumes liquidation of spot at the future's settlement price.
Perpetual reports accept separate exit spot and hedge prices. Funding is a
constant-rate/notional scenario with an explicit reference period and source
label; adapters must implement actual venue payment eligibility and schedules.

## Run and integrate

```bash
cargo test -p fq-crypto --locked
cargo run -p fq-crypto --example basis_carry --locked
cargo doc -p fq-crypto --no-deps --locked
```

The example uses pinned synthetic BTC/USD and ETH/USDC inputs and includes a
perpetual scenario whose basis loss exceeds funding receipts. It reads no live
data and has no execution connection.

Dirac should retain the complete inputs, dataset identity, model/source revision,
and resulting report. Maxwell/riskrt establish feed validity and freshness;
matching timestamps alone do not prove either. All four executions and package
intermediate states need riskrt approval and Pauli lifecycle support before
execution. This batch changes no existing consumer APIs or wire contracts.

Next: explicit currency-tagged cashflow schedules, broader financing scenarios,
and European options using the existing Black-76 implementation, followed by
implied volatility, Greeks, and volatility surfaces.
