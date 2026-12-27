//! Synthetic zero-rate risk at fixed observed spot and forward prices.
use fq_crypto::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let now = 1_797_638_400_000;
    let day = 86_400_000;
    for convention in [RateConvention::Continuous, RateConvention::Simple] {
        for (base, quote, price) in [("BTC", "USD", 60_000.0), ("ETH", "USDC", 3_000.0), ("SOL", "EUR", 100.0)] {
            let pair = AssetPair::new(Asset::new(base)?, Asset::new(quote)?)?;
            let observe = |id, kind, mid| {
                PriceObservation::new(
                    id,
                    1,
                    pair.clone(),
                    kind,
                    BidAsk::new(mid, mid)?,
                    "synthetic:anchor-risk:v1",
                    ObservationTimes { source_unix_ms: now, received_unix_ms: now },
                )
            };
            let spot = observe("spot", QuoteInstrument::Spot, price)?;
            let dated = [
                observe("30d", QuoteInstrument::Forward { expiry_unix_ms: now + 30 * day }, price * 1.01)?,
                observe("90d", QuoteInstrument::DatedFutureProxy { expiry_unix_ms: now + 90 * day }, price * 1.03)?,
            ];
            let nodes = vec![
                RateNode { maturity_unix_ms: now + 30 * day, annual_rate: 0.03 },
                RateNode { maturity_unix_ms: now + 90 * day, annual_rate: 0.05 },
                RateNode { maturity_unix_ms: now + 180 * day, annual_rate: 0.06 },
            ];
            let anchor = FinancingCurve::new("synthetic:anchor", pair.quote().clone(), now, convention, nodes)?;
            let snapshot = fit_forward_snapshot("synthetic:fit", QuoteWindow::new(now, 0, 0), spot, &dated, &anchor)?;
            let option =
                EuropeanOption::new("synthetic:call", 1, pair.clone(), OptionType::Call, price, now + 30 * day, 0.01)?.with_settlement(OptionSettlement::Base);
            let risk = quote_anchor_risk(&snapshot, &option, 0.6, 1.0, 1e-4)?;
            println!("\nSYNTHETIC QUOTE-ANCHOR RISK: {pair}, {convention:?}");
            println!("Base PV: {:.8} {quote}; observed forwards and IV held fixed", risk.base.quote_value.amount());
            for row in &risk.buckets {
                let days = (row.node.maturity_unix_ms - now) as f64 / day as f64;
                println!(
                    "{:>5.0}d: signed quote PV01 {:+.8e} {quote}, native PV01 {:+.8e} {base}, rate gamma {:+.8e}",
                    days,
                    row.quote_pv01.amount(),
                    row.settlement_pv01.amount(),
                    row.quote_gamma
                );
            }
            println!("All-node +1 bp exact PV change: {:+.8e} {quote}", risk.parallel_up.valuation.quote_value.amount() - risk.base.quote_value.amount());
        }
    }
    Ok(())
}
