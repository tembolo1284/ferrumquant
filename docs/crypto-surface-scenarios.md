# Joint market and surface scenarios

Run cargo run -p fq-crypto --example crypto_surface_scenario --locked.

Use run_surface_scenario with a fitted surface, signed positions and a
nonempty list of moves. Submit each target once. A spot multiplier scales
both sides. An absolute spot shift in quote per base targets the midpoint
and scales the spread proportionally. Dated multipliers select an observed
instrument ID and version. Quote financing shifts select an exact anchor
maturity and add to its annual rate under the original convention.

Rebuild the forward snapshot first. Unchanged option quotes stay in feed
units, so BTC premiums translate at the new spot. Signed premium moves
select ID and version and shift both sides in quote per base. Convert
these shifts at scenario spot and apply the contract multiplier as needed.
USD, USDC, USDT and EUR remain separate. Keep times, strikes, expiries,
grid, wings, basis, weighting policy, zero-bid rules and IV cap fixed.

Rebuild every chain, refit all weights and reprice every leg on the checked
grid. Invalid joint inputs, shape failures and unpriceable legs reject the
scenario. Inspect fit residuals even after success. Book Greeks freeze IV.

Each isolated move starts from the original fit. Interaction equals joint
quote P&L less all standalone quote changes and includes higher-order terms.
If isolation fails, attribution returns the zero-based move index and cause.
The valid joint valuation remains available. Do not substitute a zero.

For base-settled PV N, quote P&L equals S1*(N1-N0) plus N0*(S1-S0).
The second term is retranslation. For quote settlement use unit FX. Never
add settlement amounts to quote PV or retranslation to the joint total.

The synthetic calendar shifts spot by 4 USD/BTC, the six-month forward by
0.1 percent, the one-year anchor by 10 bp and two premiums by +0.05 and
-0.04 USD/BTC. Reference tests use an independent normal CDF, QR solution
and linear call interpolation at the original strikes. This is same-time
research valuation. Fees, fills, time roll and market validation remain open.
