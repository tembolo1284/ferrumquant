//! Synthetic quote-coordinate risk; no feed, account or order requests.
use fq_crypto::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let now = 1_797_638_400_000;
    let day = 86_400_000;
    for (base, quote, price) in [("BTC", "USD", 60_000.0), ("ETH", "USDC", 3_000.0), ("SOL", "EUR", 100.0)] {
        let pair = AssetPair::new(Asset::new(base)?, Asset::new(quote)?)?;
        let observe = |id, instrument, mid: f64| {
            PriceObservation::new(
                id,
                1,
                pair.clone(),
                instrument,
                BidAsk::new(mid * 0.9999, mid * 1.0001)?,
                "synthetic:quote-risk:v1",
                ObservationTimes { source_unix_ms: now, received_unix_ms: now },
            )
        };
        let spot = observe("spot", QuoteInstrument::Spot, price)?;
        let dated = [
            observe("30d", QuoteInstrument::DatedFutureProxy { expiry_unix_ms: now + 30 * day }, price * 1.01)?,
            observe("90d", QuoteInstrument::DatedFutureProxy { expiry_unix_ms: now + 90 * day }, price * 1.03)?,
        ];
        let anchor = FinancingCurve::new(
            "synthetic:quote-anchor",
            pair.quote().clone(),
            now,
            RateConvention::Continuous,
            vec![RateNode { maturity_unix_ms: now + 90 * day, annual_rate: 0.04 }],
        )?;
        let calibration = fit_forward_snapshot("synthetic:fit", QuoteWindow::new(now, 0, 0), spot, &dated, &anchor)?;
        let option =
            EuropeanOption::new("synthetic:call", 1, pair.clone(), OptionType::Call, price, now + 30 * day, 0.01)?.with_settlement(OptionSettlement::Base);
        let report = forward_quote_risk(&calibration, &option, 0.6, 1.0, 1e-4)?;
        println!("\nSYNTHETIC INPUT-QUOTE RISK: {pair}");
        println!("Quote PV: {:.8} {quote}; native PV: {:.10} {base}", report.base.quote_value.amount(), report.base.settlement_value.amount());
        println!("Existing frozen-carry spot delta: {:.8}", report.base.quote_spot_greeks.delta);
        println!("Fixed-IV, fixed-anchor quote buckets; delta is PV per +1 {quote}/{base}:");
        for row in &report.factors {
            println!(
                "{:>5}: quote delta {:+.8e}, quote gamma {:+.8e}, native delta {:+.8e}",
                row.observation.instrument_id(),
                row.quote_delta,
                row.quote_gamma,
                row.settlement_delta
            );
        }
    }
    Ok(())
}
