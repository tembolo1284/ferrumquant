//! Synthetic forward/volatility term structure, with bounded interpolation.
use fq_crypto::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let now = 1_797_638_400_000;
    let day = 86_400_000;
    let pair = AssetPair::new(Asset::new("BTC")?, Asset::new("USD")?)?;
    let markets = MarketStrip::new(
        SpotQuote::new(pair, 60_000.0, now)?,
        vec![
            ForwardQuote { expiry_unix_ms: now + 30 * day, forward: 60_100.0, quote_discount: 0.997 },
            ForwardQuote { expiry_unix_ms: now + 90 * day, forward: 60_600.0, quote_discount: 0.99 },
            ForwardQuote { expiry_unix_ms: now + 180 * day, forward: 61_200.0, quote_discount: 0.98 },
        ],
    )?;
    let surface = VolSurface::new(
        markets,
        vec![0.75, 1.0, 1.25],
        vec![
            SurfaceSlice { expiry_unix_ms: now + 30 * day, volatilities: vec![0.65; 3] },
            SurfaceSlice { expiry_unix_ms: now + 90 * day, volatilities: vec![0.60; 3] },
            SurfaceSlice { expiry_unix_ms: now + 180 * day, volatilities: vec![0.55; 3] },
        ],
        5.0,
    )?;
    println!("Days   K/F      Forward        IV       Total variance");
    for days in [30, 60, 90, 135, 180] {
        let expiry = now + days * day;
        let market = surface.markets().market(expiry)?;
        for x in [0.9, 1.0, 1.1] {
            let vol = surface.volatility(expiry, x * market.forward())?;
            println!("{days:>4}   {x:.2}   {:>10.2}   {:>7.3}%   {:.8}", market.forward(), 100.0 * vol, vol * vol * market.time_to_expiry_years());
        }
    }
    Ok(())
}
