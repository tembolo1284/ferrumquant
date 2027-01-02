//! Two paths with identical initial and final prices.
use fq_crypto::*;

fn main() -> Result<(), CryptoError> {
    let day = 86_400_000;
    let usd = Asset::new("USD")?;
    let pair = AssetPair::new(Asset::new("BTC")?, usd.clone())?;
    let c = ContractSpec::new("paper", 1, pair.clone(), ContractKind::DatedFuture { expiry_unix_ms: 4 * day }, Payoff::Linear, 0.5)?;
    let mark =
        |sequence, t, price| SettlementMark { contract: c.clone(), source_id: "fixture".into(), sequence, effective_unix_ms: t, available_unix_ms: t, price };
    let fee = ExecutionCosts::new(5.0, 0.0, 0.0)?;
    let trade = CarryTrade {
        contract: c.clone(),
        short_contracts: 2.0,
        spot_entry: SpotQuote::new(pair.clone(), 100_000.0, 0)?,
        spot_exit: SpotQuote::new(pair, 90_000.0, 4 * day)?,
        costs: StrategyCosts { spot_entry: fee, spot_exit: fee, hedge_entry: fee, hedge_exit: fee },
    };
    let borrowing = FinancingCurve::new("paper", usd.clone(), 0, RateConvention::Continuous, vec![RateNode { maturity_unix_ms: 5 * day, annual_rate: 0.073 }])?;
    let terms = LiquidityTerms {
        opening_cash: Money::new(20_000.0, usd.clone())?,
        credit_limit: Money::new(95_000.0, usd)?,
        borrowing,
        receipt_delay_ms: day,
        horizon_unix_ms: 5 * day,
    };
    for (label, mid) in [("base", 102_000.0), ("stress", 130_000.0)] {
        let events = [MarginEvent { mark: mark(1, day, mid), due_unix_ms: day }, MarginEvent { mark: mark(2, 4 * day, 90_000.0), due_unix_ms: 4 * day }];
        let r = replay_carry(&trade, "fixture", &mark(0, 0, 102_000.0), &events, 4 * day, &terms)?;
        println!(
            "carry-replay-v1 {label} USD gross={:.2} costs={:.2} interest={:.2} net={:.2} peak={:.2} gap={:.2}",
            r.gross_pnl.amount(),
            r.total_costs.amount(),
            r.cash.total_interest.amount(),
            r.net_pnl.amount(),
            r.cash.peak_credit.amount(),
            r.cash.peak_shortfall.amount()
        );
    }
    Ok(())
}
