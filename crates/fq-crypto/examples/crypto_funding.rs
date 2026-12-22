//! Explicit synthetic event scenarios; this does not fetch venue funding data.
use fq_crypto::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let now = 1_797_638_400_000;
    let hour = 3_600_000;
    for payoff in [Payoff::Linear, Payoff::Inverse] {
        let pair = AssetPair::new(Asset::new("BTC")?, Asset::new("USD")?)?;
        let multiplier = if payoff == Payoff::Linear { 0.01 } else { 10.0 };
        let contract = ContractSpec::new(format!("paper:BTC:{payoff:?}"), 1, pair, ContractKind::Perpetual, payoff, multiplier)?;
        let mut events = Vec::new();
        for (label, payment, source, rate, quantity, price) in [
            ("history", now - 8 * hour, FundingRateSource::Realized, 0.0001, -10.0, 60_000.0),
            ("announced", now + 8 * hour, FundingRateSource::Announced, 0.0002, -10.0, 61_000.0),
            ("smaller_position", now + 9 * hour, FundingRateSource::Forecast, -0.0001, -5.0, 59_000.0),
            ("closed", now + 16 * hour, FundingRateSource::Forecast, 0.0003, 0.0, 60_000.0),
        ] {
            events.push(FundingEvent::new(label, payment, FundingRate::new(rate, 8 * hour, source, now)?, quantity, price)?);
        }
        let discount = FinancingCurve::new(
            format!("paper:{}:discount", contract.settlement_currency()),
            contract.settlement_currency().clone(),
            now,
            RateConvention::Continuous,
            vec![RateNode { maturity_unix_ms: now + 24 * hour, annual_rate: 0.05 }],
        )?;
        let schedule = FundingSchedule::new(contract, now, events)?;
        let report = value_funding(&schedule, &discount, now - 24 * hour, now + 24 * hour)?;
        println!("\nSYNTHETIC DISCRETE FUNDING: {}", report.instrument_id);
        for line in &report.lines {
            println!(
                "  {:>16}: {:+.10} {} ({:?})",
                line.cashflow.event.event_id(),
                line.cashflow.amount.amount(),
                line.cashflow.amount.currency(),
                line.cashflow.event.rate().source()
            );
        }
        println!("  Historical amount: {:+.10} {}", report.realized_amount.amount(), report.realized_amount.currency());
        println!("  Future funding PV: {:+.10} {}", report.future_present_value.amount(), report.future_present_value.currency());
    }
    Ok(())
}
