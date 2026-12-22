//! Synthetic financing inputs, not current executable borrowing/lending offers.
use fq_crypto::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let now = 1_797_638_400_000;
    let day = 86_400_000;
    let pair = AssetPair::new(Asset::new("BTC")?, Asset::new("USD")?)?;
    let make_curve = |id, currency, first, last| {
        FinancingCurve::new(
            id,
            currency,
            now,
            RateConvention::Simple,
            vec![RateNode { maturity_unix_ms: now + 30 * day, annual_rate: first }, RateNode { maturity_unix_ms: now + 90 * day, annual_rate: last }],
        )
    };
    let btc_lending = make_curve("paper:BTC:lending:v1", pair.base().clone(), 0.01, 0.015)?;
    let usd_borrowing = make_curve("paper:USD:borrowing:v1", pair.quote().clone(), 0.08, 0.09)?;
    let usd_lending = make_curve("paper:USD:lending:v1", pair.quote().clone(), 0.04, 0.045)?;
    let spot = SpotQuote::new(pair, 60_000.0, now)?;
    let principal = Money::new(10_000.0, usd_borrowing.currency().clone())?;
    println!("SYNTHETIC FINANCING: ACT/365F simple zero rates, log-DF interpolation");
    println!("Days    Borrow cost USD    Lend income USD    BTC/USD carry forward");
    for days in [30, 60, 90] {
        let expiry = now + days * day;
        let cost = usd_borrowing.interest(&principal, now, expiry)?;
        let income = usd_lending.interest(&principal, now, expiry)?;
        let factors = financed_carry(&spot, expiry, &btc_lending, &usd_borrowing)?;
        println!("{days:>4}    {:>15.6}    {:>15.6}    {:>21.6}", cost.amount(), income.amount(), factors.forward_price(&spot)?);
    }
    Ok(())
}
