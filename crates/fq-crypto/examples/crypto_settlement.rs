//! Synthetic BTC payment with deliberately exaggerated discounting.
use fq_crypto::*;

fn main() -> Result<(), OptionError> {
    let expiry = 1_800_000_000_000;
    let now = expiry + 7;
    let due = now + 31_536_000_000;
    let pair = AssetPair::new(Asset::new("BTC")?, Asset::new("USD")?)?;
    let option = EuropeanOption::new("paper:call", 2, pair.clone(), OptionType::Call, 100_000.0, expiry, 0.5)?.with_settlement(OptionSettlement::Base);
    let position = SurfacePosition::new(option.clone(), 2.0)?;
    let fixing = ExpiryFixing { option, source_id: "paper:index".into(), effective_unix_ms: expiry, available_unix_ms: now, price: 125_000.0 };
    let cf = OptionCashflow::new(&position, "paper:index", due, &fixing, now)?;
    let node = RateNode { maturity_unix_ms: due, annual_rate: 0.25 };
    let curve = FinancingCurve::new("paper:BTC", pair.base().clone(), now, RateConvention::Simple, vec![node])?;
    for price in [100_000.0, 150_000.0] {
        let pv = cf.future_pv(&curve, Some(&SpotQuote::new(pair.clone(), price, now)?))?;
        println!(
            "settlement-v1 spot={price:.0} BTC={:.4} pv_BTC={:.4} pv_USD={:.2} retranslation_USD={:.2}",
            cf.native().amount(),
            pv.native_pv.amount(),
            pv.quote_pv.amount(),
            pv.retranslation.amount()
        );
    }
    Ok(())
}
