# Offline futures variation margin v1

Supply one unchanged signed position in a dated future, a settled baseline
and one or more consecutive official marks. Each mark must match the entire
contract specification and expected source. The baseline earns no cashflow.
Sequence numbers are per contract and source. The caller must establish the
schedule and completeness through cutoff, including any missing tail.

All times are UTC Unix milliseconds. Effective times and payment due times
each increase strictly. Availability is nondecreasing. Each mark must be
available between its effective time and cutoff inclusive. Payment may fall
before publication or after cutoff but cannot precede the effective time.
At or after expiry the final mark must be effective exactly at expiry.
No later marks or spot substitutes are accepted.

For signed count n, multiplier m and consecutive prices a and b, each
interval uses ContractSpec::pnl. Linear pays n m (b - a) in quote.
Inverse pays n m (1/a - 1/b) in base. Positive means receivable.
Due by cutoff and due later are signed subtotals of known flows.
Peak shortfall measures the largest cumulative deficit across all supplied
due dates starting from zero, assuming earlier receipts can be reused.
These are undiscounted analytical amounts before fees. No posting is inferred.

Inverse translation optionally values the net once at same-pair cutoff spot.
Linear already settles in quote. USD, USDC, USDT and EUR remain distinct.
Maxwell supplies data and Dirac owns research. Account collateral and
admission belong to riskrt. Execution and reconciliation belong to Pauli.

Run `cargo run -p fq-crypto --example crypto_variation_margin --locked`.
The synthetic linear short owes 25,000 USD before receiving 45,000 USD.
Its 20,000 USD net alone hides the interim cash requirement.

## Changing positions

Use position_margin with a settled opening balance in signed integer lots,
a positive number of contracts per lot and all fills through the last mark.
The position may start flat. Lot counts have magnitude below 2^53. Counts
are integral while prices, contract conversion and cashflows use f64.

Supply unique fill IDs and exact contract specifications. Positive lots buy.
Effective times must increase strictly between marks. Equal timestamps,
fills on a mark and fills after the last mark are rejected. Each fill must
be available at or after its effective time and by cutoff. Late evidence
can revise a historical calculation. The caller provides complete history.

Accrue each price move on the preceding position. Split a reversal into
closed and newly opened lots at one fill price. Only the next official
mark generates the interval cashflow. Adding realized P&L again would
double count it. Fees and intraday collateral remain outside this calculation.

To continue before expiry, use the last mark, remaining lots and unchanged
lot size with only subsequent fills. Carry outstanding payments separately.
Expiry settles the residual position to zero. Peak shortfall spans the
supplied window and assumes a zero starting cash balance.

In the linear example buy one lot at 110,000 against a two-lot short.
Buy three at 100,000 to close the last short and open two long. The two
settlements are minus 17,500 and minus 7,500 USD.
