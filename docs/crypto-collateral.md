# Offline collateral coverage v1

Supply a nonnegative requirement and positive lots already selected by
the caller. Lot IDs must be unique. Supply one rule per represented asset.
An empty pool has zero value. Lines and sums follow ascending lot ID.

Same-currency amounts use face value before haircuts. Otherwise require
a direct spot bid from the specified source with the lot asset as base
and requirement currency as quote. QuoteWindow checks both clocks.
USD, USDC, USDT and EUR are distinct. No peg or cross rate is inferred.
The bid is a valuation input. Size and realized liquidation costs are unknown.

For gross value G, adjusted value is G times (1 - haircut / 10000).
Stress first reduces G by the price drop, then applies the absolute
stressed haircut. The haircut cannot ease under stress. All shocks and
haircuts are in 0 through 10000 basis points. A same-currency price drop
is invalid. Surplus and shortfall compare adjusted value with the supplied
requirement. The report retains the observations and scenario terms.

A historical peak shortfall can be a comparison amount. A snapshot at
one cutoff cannot establish that cash was available on earlier due dates.
These are f64 analytics. riskrt owns eligibility, limits, exact balances
and reservations. Pauli owns execution and reconciliation.

Run `cargo run -p fq-crypto --example crypto_collateral --locked`.
The synthetic USD pool covers 9,000 with 960.40 to spare at baseline
and has a shortfall of 2,706.20 under stress.
