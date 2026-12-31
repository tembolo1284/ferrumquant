# European expiry cashflows

Use OptionMarket before expiry. For a cash-equivalent payoff, pass the eligible
SurfacePosition, prescribed source, contractual due time, independent ExpiryFixing
and replay cutoff to OptionCashflow::new. Resolve the fixing contract from the
original evidence. Copying the position identity onto unrelated data defeats
the check. The full specification and exact source must match.

Times are UTC Unix milliseconds. Effective time equals expiry. Availability
is the first time the observation was usable. Require expiry <= availability
<= cutoff and due >= expiry. A missing fixing cannot construct a flow.
Wait for evidence even for a flat position. Spot never supplies a fixing.
Delayed receipt can follow the due time. At or after due, retain the amount
for historical analysis and reject future_pv. Payment status remains unknown.

EuropeanOption::payoff applies the signed position and multiplier once.
For native amount C and native discount D from cutoff to due, native PV is
N = C * D. Quote settlement needs no spot and has zero retranslation.
For base settlement with fixing F and same-pair cutoff spot S, distinguish
C * F at expiry, N * F at the fixing rate and N * S at current spot.
Retranslation N * (S - F) is already included in N * S.

Run `cargo run -p fq-crypto --example crypto_settlement --locked`.
Two half-BTC calls struck at 100,000 fix at 125,000. They pay 0.2 BTC,
equivalent to 25,000 USD at fixing. A synthetic one-year simple rate of
25% gives 0.16 BTC PV. At 150,000 spot, USD PV is 24,000 including
4,000 of retranslation. USD, USDC, USDT and EUR remain distinct.

These analytical amounts exclude premium, fees, rounding, realized P&L,
variation margin and collateral. Venues that deliver futures need separate
lifecycle models. Maxwell supplies data, Dirac owns research, riskrt owns
admission and Pauli owns execution and reconciliation.
