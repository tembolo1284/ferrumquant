//! Synthetic held-to-expiry economics for both sides of the same trade.
use fq_crypto::*;

fn main() -> Result<(), OptionError> {
    let t = 1_800_000_000_000;
    let due = t + 10;
    let btc = Asset::new("BTC")?;
    let usd = Asset::new("USD")?;
    let pair = AssetPair::new(btc.clone(), usd.clone())?;
    let option = EuropeanOption::new("paper:call", 2, pair.clone(), OptionType::Call, 100_000.0, t, 0.5)?.with_settlement(OptionSettlement::Base);
    let fixing = ExpiryFixing { option: option.clone(), source_id: "paper:index".into(), effective_unix_ms: t, available_unix_ms: t + 1, price: 125_000.0 };
    let event = |time, price, fee| -> Result<_, CryptoError> {
        Ok(OptionCashEvent { effective_unix_ms: time, available_unix_ms: time, fee, spot: Some(SpotQuote::new(pair.clone(), price, time)?) })
    };
    for n in [2.0, -2.0] {
        let position = SurfacePosition::new(option.clone(), n)?;
        let flow = OptionCashflow::new(&position, "paper:index", due, &fixing, due)?;
        let entry = OptionEntry {
            position,
            premium: Money::new(0.02, btc.clone())?,
            unit: PremiumUnit::PerContract,
            event: event(t - 100, 100_000.0, Money::new(0.001, btc.clone())?)?,
        };
        let r = expiry_pnl(&entry, &flow, &event(due, 150_000.0, Money::new(25.0, usd.clone())?)?)?;
        println!(
            "expiry-v1 n={n} gross={:.2} fees={:.2} net={:.2} fixing_fx={:.2} entry_fx={:.2} retained={:.2} USD",
            r.gross_quote.amount(),
            r.fees_quote.amount(),
            r.net_quote_pnl.amount(),
            r.fixing_to_due.amount(),
            r.entry_retranslation.amount(),
            r.retained_quote_value.amount()
        );
    }
    Ok(())
}
