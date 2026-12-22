//! Independent synthetic BTC/USD and ETH/USDC books. Currencies stay separate.
use fq_crypto::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let now = 1_797_638_400_000;
    let day = 86_400_000;
    for (base, quote, spot_price, multiplier) in [("BTC", "USD", 60_000.0, 0.01), ("ETH", "USDC", 3_000.0, 0.1)] {
        let pair = AssetPair::new(Asset::new(base)?, Asset::new(quote)?)?;
        let markets = MarketStrip::new(
            SpotQuote::new(pair.clone(), spot_price, now)?,
            vec![
                ForwardQuote { expiry_unix_ms: now + 30 * day, forward: spot_price * 1.002, quote_discount: 0.997 },
                ForwardQuote { expiry_unix_ms: now + 180 * day, forward: spot_price * 1.02, quote_discount: 0.98 },
            ],
        )?;
        let surface = VolSurface::new(
            markets,
            vec![0.6, 0.8, 1.0, 1.2, 1.5],
            vec![
                SurfaceSlice { expiry_unix_ms: now + 30 * day, volatilities: vec![0.6; 5] },
                SurfaceSlice { expiry_unix_ms: now + 180 * day, volatilities: vec![0.6; 5] },
            ],
            5.0,
        )?;
        let near = EuropeanOption::new(format!("paper:{base}:near_call"), 1, pair.clone(), OptionType::Call, spot_price, now + 90 * day, multiplier)?
            .with_settlement(OptionSettlement::Base);
        let far = EuropeanOption::new(format!("paper:{base}:far_put"), 1, pair, OptionType::Put, spot_price, now + 180 * day, multiplier)?;
        let book = [SurfacePosition::new(near, 1.0)?, SurfacePosition::new(far, 1.0)?];
        let scenarios = [
            Scenario::new("flat", 1.0, 0.0, 0.0)?,
            Scenario::new("spot_down_10", 0.9, 0.0, 0.0)?,
            Scenario::new("spot_up_10", 1.1, 0.0, 0.0)?,
            Scenario::new("vol_up_10pt", 1.0, 0.0, 0.10)?,
            Scenario::new("rates_up_100bp", 1.0, 0.01, 0.0)?,
        ];
        println!("\n{base}/{quote} base PV: {:.8} {quote}", value_option_book(&surface, &book)?.quote_value.amount());
        for result in run_scenarios(&surface, &book, &scenarios)? {
            println!("{:>18}: PV {:>12.8}, change {:>12.8} {quote}", result.scenario.name(), result.shocked.quote_value.amount(), result.quote_pnl.amount());
        }
    }
    Ok(())
}
