//! Same short future under two hypothetical financing arrangements.
use fq_crypto::*;

fn main() -> Result<(), CryptoError> {
    let day = 86_400_000;
    let usd = Asset::new("USD")?;
    let pair = AssetPair::new(Asset::new("BTC")?, usd.clone())?;
    let c = ContractSpec::new("paper", 1, pair, ContractKind::DatedFuture { expiry_unix_ms: 4 * day }, Payoff::Linear, 1.0)?;
    let mark =
        |sequence, t, price| SettlementMark { contract: c.clone(), source_id: "fixture".into(), sequence, effective_unix_ms: t, available_unix_ms: t, price };
    let events = [MarginEvent { mark: mark(1, day, 125_000.0), due_unix_ms: day }, MarginEvent { mark: mark(2, 4 * day, 80_000.0), due_unix_ms: 4 * day }];
    let pos = FuturesPosition { opening_lots: -1, contracts_per_lot: 1.0, fills: &[] };
    for (label, limit, annual_rate, lag) in [("base", 16_000.0, 0.073, 0), ("stress", 12_000.0, 0.1825, 2 * day)] {
        let borrowing = FinancingCurve::new(label, usd.clone(), 0, RateConvention::Continuous, vec![RateNode { maturity_unix_ms: 6 * day, annual_rate }])?;
        let terms = LiquidityTerms {
            opening_cash: Money::new(10_000.0, usd.clone())?,
            credit_limit: Money::new(limit, usd.clone())?,
            borrowing,
            receipt_delay_ms: lag,
            horizon_unix_ms: 6 * day,
        };
        let r = margin_liquidity(&c, "fixture", pos, &mark(0, 0, 100_000.0), &events, 4 * day, &terms)?;
        println!(
            "liquidity-v1 {label} USD peak={:.2} gap={:.2} interest={:.2} cutoff={:.2} close={:.2} net={:.2}",
            r.peak_credit.amount(),
            r.peak_shortfall.amount(),
            r.total_interest.amount(),
            r.balance_at_cutoff.amount(),
            r.closing_balance.amount(),
            r.net_after_financing.amount()
        );
    }
    Ok(())
}
