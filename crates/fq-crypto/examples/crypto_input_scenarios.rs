//! Synthetic same-time portfolio scenarios with joint input refitting.
use fq_crypto::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let now = 1_797_638_400_000;
    let day = 86_400_000;
    for (base, quote, price) in [("BTC", "USD", 60_000.0), ("ETH", "USDC", 3_000.0), ("SOL", "EUR", 150.0)] {
        let pair = AssetPair::new(Asset::new(base)?, Asset::new(quote)?)?;
        let observation = |id, instrument, mid: f64| {
            PriceObservation::new(
                id,
                1,
                pair.clone(),
                instrument,
                BidAsk::new(mid * 0.999, mid * 1.001)?,
                "synthetic:input-scenarios:v1",
                ObservationTimes { source_unix_ms: now, received_unix_ms: now },
            )
        };
        let spot = observation("spot", QuoteInstrument::Spot, price)?;
        let dated = [
            observation("forward_30d", QuoteInstrument::Forward { expiry_unix_ms: now + 30 * day }, price * 1.01)?,
            observation("future_proxy_180d", QuoteInstrument::DatedFutureProxy { expiry_unix_ms: now + 180 * day }, price * 1.04)?,
        ];
        let anchor = FinancingCurve::new(
            "quote-anchor",
            pair.quote().clone(),
            now,
            RateConvention::Continuous,
            vec![RateNode { maturity_unix_ms: now + 30 * day, annual_rate: 0.04 }, RateNode { maturity_unix_ms: now + 180 * day, annual_rate: 0.045 }],
        )?;
        let calibration = fit_forward_snapshot("synthetic:portfolio:v1", QuoteWindow::new(now, 0, 0), spot, &dated, &anchor)?;
        let mut positions = Vec::new();
        for (id, days, settlement, contracts, volatility) in
            [("call_base", 30, OptionSettlement::Base, 2.0, 0.6), ("put_quote", 90, OptionSettlement::Quote, -1.0, 0.65)]
        {
            let kind = if id == "call_base" { OptionType::Call } else { OptionType::Put };
            let option = EuropeanOption::new(id, 1, pair.clone(), kind, price, now + days * day, 0.01)?.with_settlement(settlement);
            positions.push(OptionPosition::new(option, volatility, contracts)?);
        }
        let scenarios = [
            InputScenario::new("flat", 1.0, vec![1.0; 2], vec![0.0; 2], 0.0)?,
            InputScenario::new("spot_down_only", 0.9, vec![1.0; 2], vec![0.0; 2], 0.0)?,
            InputScenario::new("joint_stress", 0.9, vec![0.92, 0.95], vec![0.01, 0.015], 0.1)?,
        ];
        let report = run_input_scenarios(&calibration, &positions, &scenarios)?;
        println!("\nSYNTHETIC JOINT INPUT SCENARIOS: {pair}");
        println!("Base quote PV: {:.8} {quote}", report.base.quote_value.amount());
        for result in report.scenarios {
            println!(
                "{:>16}: quote PV {:.8}, quote P&L {:+.8} {quote}",
                result.scenario.name(),
                result.shocked.quote_value.amount(),
                result.quote_pnl.amount()
            );
            for amount in result.settlement_pnl {
                println!("                  native PV change {:+.10} {}", amount.amount(), amount.currency());
            }
        }
    }
    Ok(())
}
