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
