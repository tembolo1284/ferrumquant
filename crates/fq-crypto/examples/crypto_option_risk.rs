//! Synthetic same-pair books with frozen-IV theta and financing sensitivities.
use fq_crypto::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let now = 1_797_638_400_000;
    let year = 365 * 86_400_000;
    let quarter = now + year / 4;
    let half = now + year / 2;
    for (base, quote, spot, multiplier) in [("BTC", "USD", 60_000.0, 0.01), ("ETH", "USDC", 3_000.0, 0.1)] {
        let pair = AssetPair::new(Asset::new(base)?, Asset::new(quote)?)?;
        let mut quotes = Vec::new();
        for expiry in [quarter, half] {
            let time = (expiry - now) as f64 / year as f64;
            quotes.push(ForwardQuote { expiry_unix_ms: expiry, forward: spot * (0.03 * time).exp(), quote_discount: (-0.05 * time).exp() });
        }
        let markets = MarketStrip::new(SpotQuote::new(pair.clone(), spot, now)?, quotes)?;
        let call_strike = markets.market(half)?.forward();
        let put_strike = markets.market(quarter)?.forward();
        let surface = VolSurface::new(
            markets,
            vec![0.8, 1.0, 1.2],
            vec![SurfaceSlice { expiry_unix_ms: quarter, volatilities: vec![0.6; 3] }, SurfaceSlice { expiry_unix_ms: half, volatilities: vec![0.6; 3] }],
            5.0,
        )?;
        let call = EuropeanOption::new(format!("paper:{base}:call:H"), 1, pair.clone(), OptionType::Call, call_strike, half, multiplier)?
            .with_settlement(OptionSettlement::Base);
        let put = EuropeanOption::new(format!("paper:{base}:put:Q"), 1, pair, OptionType::Put, put_strike, quarter, multiplier)?;
        let positions = vec![SurfacePosition::new(call, 1.0)?, SurfacePosition::new(put, -1.0)?];
        let risk = risk_option_book(&surface, &positions)?;
        println!("\nSYNTHETIC FROZEN-IV OPTION RISK: {}", risk.pair);
        println!("Quote PV:          {:.8} {quote}", risk.quote_value.amount());
        println!("Spot delta:        {:.8}", risk.quote_spot_greeks.delta);
        println!("Vega per vol pt:   {:.8} {quote}", risk.quote_spot_greeks.vega / 100.0);
        println!("Theta per day:     {:.8} {quote}", risk.quote_carry_greeks.theta_per_day());
        println!("Base rate +1 bp:   {:+.8} {quote}", risk.quote_carry_greeks.base_rho_per_bp());
        println!("Quote rate +1 bp:  {:+.8} {quote}", risk.quote_carry_greeks.quote_rho_per_bp());
        for bucket in &risk.expiries {
            let days = (bucket.expiry_unix_ms - now) as f64 / 86_400_000.0;
            println!(
                "  {days:>6.2} days: theta/day {:+.8}, base/bp {:+.8}, quote/bp {:+.8} {quote}",
                bucket.quote_carry_greeks.theta_per_day(),
                bucket.quote_carry_greeks.base_rho_per_bp(),
                bucket.quote_carry_greeks.quote_rho_per_bp()
            );
        }
        for leg in &risk.legs {
            println!(
                "  {} native theta/day: {:+.10} {}",
                leg.valuation.instrument_id,
                leg.settlement_carry_greeks.theta_per_day(),
                leg.valuation.settlement_value.currency()
            );
        }
    }
    Ok(())
}
