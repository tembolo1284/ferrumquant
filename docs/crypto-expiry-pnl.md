# Held-to-expiry economic P&L

Use expiry_pnl for one unchanged, nonzero European position with an upfront
premium. The full specification and signed quantity must match the verified
OptionCashflow. This is a historical calculation through contractual due time.
Pauli owns evidence of actual payment. Exclude early closes, discounting,
financing, rebates, collateral, account rounding and variation margin.

Entry precedes expiry. The second event is effective exactly at payment due.
Each availability time is the latest first-usable time of all data in that
event, including its fee, premium if applicable and conversion mark. Supply
only evidence available by the cashflow cutoff, even for delayed replay.
All times are UTC Unix milliseconds. A supplied spot must match the event
time and pair. Every nonzero base leg needs its event spot. Retained base
balances also need due spot. The expiry fixing cannot replace either mark.

Multiply the nonnegative premium by minus signed contracts. Apply the base
multiplier once for PerBaseUnit only. Entry and due fees are nonnegative
position totals charged once each. Any leg can use base or quote. Preserve
both native balances and keep USD, USDC, USDT and EUR distinct.

Translate signed premium at entry and payout at due to get gross_quote.
Subtract fees translated on their own dates for net_quote_pnl. For a base
payout B, fixing_to_due is B times (due spot minus fixing), already included
in gross. Holding the native cash instead adds entry_retranslation, the net
base entry amount times (due spot minus entry spot). Check this identity
within floating-point tolerance.

    retained_quote_value = net_quote_cash + net_base_cash * due_spot
                         = net_quote_pnl + entry_retranslation

Run `cargo run -p fq-crypto --example crypto_expiry_pnl --locked`.
The long pays 0.04 BTC plus a 0.001 BTC fee at 100,000. At 125,000 fixing
the payout is 0.2 BTC. At 150,000 due spot with a 25 USD fee the event-time
net is 25,875 USD. Holding 0.159 BTC and minus 25 USD gives 23,825 USD.
