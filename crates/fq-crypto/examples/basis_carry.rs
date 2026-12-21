//! Deterministic synthetic examples; no market feed or order connection.
use fq_core::time::Date;
use fq_crypto::{
    Asset, AssetPair, CarryFactors, CarryReport, CashAndCarry, ContractKind, ContractSpec, ExecutionCosts, FundingRate, FundingRateSource, Payoff, SpotQuote,
    StrategyCosts,
};
use fq_rates::curve::DiscountCurve;

fn print_report(label: &str, report: &CarryReport) {
    println!("\n{label}: {}", report.instrument_id);
    println!("  Spot/yield P&L: {:>12.6}", report.spot_and_yield_pnl.amount());
    println!("  Hedge P&L:      {:>12.6}", report.hedge_pnl.amount());
    println!("  Funding:        {:>12.6}", report.funding_cashflow.amount());
    println!("  Entry costs:    {:>12.6}", report.entry_costs.amount());
    println!("  Exit costs:     {:>12.6}", report.exit_costs.amount());
    println!("  Financing:      {:>12.6}", report.financing_cost.amount());
    println!("  Net P&L:        {:>12.6} {}", report.net_pnl.amount(), report.net_pnl.currency());
    println!("  Annualized net/principal: {:.4}%", report.simple_annualized_net_return * 100.0);
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let date = Date::from_ymd(2026, 12, 19)?;
    let now = u64::try_from(date.unix_days())? * 86_400_000;
    let expiry = now + 30 * 86_400_000;
    let base_yield = DiscountCurve::flat(date, 0.0, date.add_years(1)?)?;
    let quote_finance = DiscountCurve::flat(date, 0.05, date.add_years(1)?)?;
    let spot_cost = ExecutionCosts::new(10.0, 1.0, 1.0)?;
    let hedge_cost = ExecutionCosts::new(5.0, 1.0, 1.0)?;
    let costs = StrategyCosts { spot_entry: spot_cost, spot_exit: spot_cost, hedge_entry: hedge_cost, hedge_exit: hedge_cost };

    for (base, quote, spot_price, future_price, quantity, multiplier) in
        [("BTC", "USD", 60_000.0, 61_500.0, 0.01, 0.001), ("ETH", "USDC", 3_000.0, 3_075.0, 1.0, 0.01)]
    {
        let pair = AssetPair::new(Asset::new(base)?, Asset::new(quote)?)?;
        let spot = SpotQuote::new(pair.clone(), spot_price, now)?;
        let hedge = ContractSpec::new(
            format!("paper:{base}{quote}:future"),
            1,
            pair.clone(),
            ContractKind::DatedFuture { expiry_unix_ms: expiry },
            Payoff::Linear,
            multiplier,
        )?;
        let carry = CarryFactors::from_curves(pair, now, expiry, &base_yield, &quote_finance)?;
        let strategy = CashAndCarry::new(spot, hedge, future_price, now, quantity)?;
        print_report("DATED SCENARIO", &strategy.dated_report(&carry, costs, spot_price * 0.9)?);
    }

    let pair = AssetPair::new(Asset::new("BTC")?, Asset::new("USD")?)?;
    let spot = SpotQuote::new(pair.clone(), 60_000.0, now)?;
    let hedge = ContractSpec::new("paper:BTCUSD:perpetual", 1, pair.clone(), ContractKind::Perpetual, Payoff::Linear, 0.001)?;
    let carry = CarryFactors::from_curves(pair, now, now + 3 * 86_400_000, &base_yield, &quote_finance)?;
    let strategy = CashAndCarry::new(spot, hedge, 60_100.0, now, 0.01)?;
    let funding = FundingRate::new(0.0001, 8 * 3_600_000, FundingRateSource::Forecast, now)?;
    print_report("PERPETUAL: CONSTANT FUNDING, WIDER EXIT BASIS", &strategy.perpetual_report(&carry, costs, 60_000.0, 60_500.0, funding, 60_100.0)?);
    Ok(())
}
