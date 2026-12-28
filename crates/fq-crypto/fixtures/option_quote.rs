use fq_crypto::*;

// Synthetic one-year ATM forward. Spot 80, forward 100, quote DF 0.8.
pub fn fixture() -> Result<(ForwardCalibration, EuropeanOption, OptionQuote), OptionError> {
    let now = 1_797_638_400_000;
    let expiry = now + 365 * 86_400_000;
    let pair = AssetPair::new(Asset::new("BTC")?, Asset::new("USD")?)?;
    let times = ObservationTimes { source_unix_ms: now - 100, received_unix_ms: now - 20 };
    let observe = |id, kind, price| PriceObservation::new(id, 1, pair.clone(), kind, BidAsk::new(price, price)?, "synthetic:forward", times);
    let anchor = FinancingCurve::new("usd", pair.quote().clone(), now, RateConvention::Simple, vec![RateNode { maturity_unix_ms: expiry, annual_rate: 0.25 }])?;
    let fit = fit_forward_snapshot(
        "atm",
        QuoteWindow::new(now, 100, 20),
        observe("spot", QuoteInstrument::Spot, 80.0)?,
        &[observe("1y", QuoteInstrument::Forward { expiry_unix_ms: expiry }, 100.0)?],
        &anchor,
    )?;
    let option = EuropeanOption::new("BTC:C100", 7, pair.clone(), OptionType::Call, 100.0, expiry, 0.25)?.with_settlement(OptionSettlement::Base);
    let q = OptionQuote {
        instrument_id: "BTC:C100".into(),
        specification_version: 7,
        source_id: "synthetic:options".into(),
        times,
        unit: PremiumUnit::PerContract,
        bid: Money::new(1.5931134910811593, pair.quote().clone())?,
        ask: Money::new(9.029875289997056, pair.quote().clone())?,
    };
    Ok((fit, option, q))
}
