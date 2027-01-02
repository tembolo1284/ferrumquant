# Dated cash-and-carry replay v1

Use replay_carry for an offline round trip in one quote cash account.
Buy the hedge quantity times its multiplier in spot. Hold inventory
without lending. Short a fixed positive number of linear dated contracts
at a baseline mark known at entry. Sell spot at expiry. The supplied exit
spot may differ from the final settlement. SpotQuote values are explicit
scenario inputs at those times. The caller establishes availability,
execution assumptions and schedule completeness. Cutoff must reach expiry.

Charge spot and hedge entry costs at entry, spot exit costs at expiry and
the hedge exit cost at final payment due time. StrategyCosts uses each
leg's own absolute quote notional. Set any embedded costs to zero.
Spot cash is immediate. Delay only positive variation receipts.
At a shared timestamp debit before credit. Accrue borrowing on the prior
combined deficit only, including through any delay after expiry. Do not
add the separate financing estimate from CashAndCarry::dated_report.

Count the supplied variation flows once. Check their sum against endpoint
hedge P&L. Independently compare the change from opening to closing cash
with spot P&L plus variation less all four charges and interest. Each
residual must be within 1e-9 times max(1, abs(left), abs(right)).
Inputs and results are f64 analytics. Large balances may lose precision
and fail reconciliation. See crypto-margin-liquidity.md for the grid,
curve, credit limit and hypothetical continuation after a funding gap.

Run `cargo run -p fq-crypto --example crypto_carry_replay --locked`.
Both paths buy at 100,000, short at 102,000 and exit at 90,000.
An interim mark of 130,000 creates a credit gap despite positive final
economics. No automatic collateral conversion, cross-account netting,
liquidation, initial margin or execution is modeled. Market validation
remains open. Dirac owns research, riskrt admission and Pauli execution.
