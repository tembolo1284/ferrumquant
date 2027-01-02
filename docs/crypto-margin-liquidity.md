# Dated margin liquidity v1

Use margin_liquidity to compare financing scenarios for the same futures
position. It replays position_margin once, including fills. All inputs
are offline assumptions. Provide complete settlements through cutoff.
A mark and its fills must be available by both cutoff and payment due time.
Known amounts due after cutoff are projections. No new marks are forecast.

Opening cash and the credit limit are nonnegative in settlement units.
Both are assumed available from the baseline effective time. The borrowing
curve starts there and must cover the horizon, with nonnegative forward
rates. No FX, automatic collateral sale or interest on idle cash is assumed.

Use UTC Unix milliseconds. Pay each debit on its due date. Delay only
positive receipts by the specified lag. Include all dues, delayed receipts,
curve nodes through horizon, cutoff and horizon in the checkpoint grid.
The horizon must cover cutoff and every cash event. At each checkpoint
capitalize ACT/365F interval interest on prior debt, apply the debit, test
the credit limit, then use receipts to repay debt before retaining cash.
Negative closing balances represent borrowing. The first gap time is a
checkpoint observation. A continuous breach may have occurred earlier.

Peak credit includes interest immediately before repayment. Peak shortfall
is the maximum excess over the limit. After any gap the path continues
assuming hypothetical extra credit at the same rate. Terminal net equals
total native variation less interest and excludes opening cash. This f64
scenario cannot establish solvency, credit availability or actual posting.
riskrt owns limits and reservations. Pauli owns settlement reconciliation.

Run `cargo run -p fq-crypto --example crypto_liquidity --locked`.
A short owes USD 25,000 on day one and receives 45,000 due on day four.
Both cases start with 10,000 cash. Stress reduces the line from 16,000 to
12,000, raises the continuous rate from 7.3% to 18.25% and delays receipt
until day six. The credit gap peaks at 3,037.55 despite positive final net.
