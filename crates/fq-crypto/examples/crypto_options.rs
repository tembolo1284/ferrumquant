//! Pinned synthetic option examples; valuation only.
use fq_crypto::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let now = 1_797_638_400_000;
    let expiry = now + 90 * 86_400_000;
    for (base, quote, spot_price, multiplier, settlement) in
        [("BTC", "USD", 60_000.0, 1.0, OptionSettlement::Base), ("ETH", "USDC", 3_000.0, 0.1, OptionSettlement::Quote)]
    {
        let pair = AssetPair::new(Asset::new(base)?, Asset::new(quote)?)?;
        let spot = SpotQuote::new(pair.clone(), spot_price, now)?;
        let quote_discount = (-0.05_f64 * 90.0 / 365.0).exp();
        let market = OptionMarket::new(spot, CarryFactors::new(pair.clone(), now, expiry, 1.0, quote_discount)?)?;
        let option = EuropeanOption::new(format!("paper:{base}:call"), 1, pair, OptionType::Call, spot_price, expiry, multiplier)?.with_settlement(settlement);
        let value = market.value(&option, 0.6, 1.0)?;
        let iv = implied_volatility(&option, &market, &value.settlement_value, 5.0)?;
        println!("\n{}", value.instrument_id);
        println!("Quote PV: {:.8} {}", value.quote_value.amount(), value.quote_value.currency());
        println!("Settlement PV: {:.8} {}", value.settlement_value.amount(), value.settlement_value.currency());
        println!("Quote spot delta: {:.8}", value.quote_spot_greeks.delta);
        println!("Settlement PV spot delta: {:.8}", value.settlement_spot_greeks.delta);
        println!("Quote vega per 1% volatility: {:.8}", value.quote_spot_greeks.vega / 100.0);
        println!("Recovered IV: {:.6}%", 100.0 * iv);
    }
    Ok(())
}
