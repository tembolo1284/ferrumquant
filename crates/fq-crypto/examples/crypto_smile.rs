//! A single-expiry synthetic smile. Inputs are not live venue quotes.
use fq_crypto::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let now = 1_797_638_400_000;
    let expiry = now + 90 * 86_400_000;
    let pair = AssetPair::new(Asset::new("BTC")?, Asset::new("USD")?)?;
    let market = OptionMarket::from_forward(SpotQuote::new(pair, 60_000.0, now)?, expiry, 60_600.0, 0.99)?;
    let smile = VolSmile::new(market, &[(45_000.0, 0.65), (60_000.0, 0.60), (75_000.0, 0.62)], 5.0)?;
    println!("Strike       Call PV / BTC (USD)       Implied vol");
    for strike in [45_000.0, 52_500.0, 60_000.0, 67_500.0, 75_000.0] {
        println!("{strike:>9.2}    {:>16.8}           {:.4}%", smile.call_price(strike)?.amount(), smile.volatility(strike)? * 100.0);
    }
    Ok(())
}
