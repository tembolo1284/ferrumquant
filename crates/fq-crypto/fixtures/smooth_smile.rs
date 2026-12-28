use fq_crypto::*;
#[path = "option_chain.rs"]
pub mod paired;

pub fn basis() -> SmileBasis {
    SmileBasis { core_vol: 0.2, wide_vol: 0.55, shift: 0.18, floor: 0.01 }
}

// Independent normal-CDF reference, one year, F=100, DF=0.8.
pub fn sample() -> Result<(ForwardCalibration, Vec<(EuropeanOption, OptionQuote)>), OptionError> {
    let (fit, inputs) = paired::chain()?;
    let (o, q) = &inputs[0];
    let mut quotes = Vec::new();
    for (k, p) in [
        (70.0, 2.4658716662899502),
        (80.0, 4.1696917685608),
        (90.0, 6.781471571468947),
        (100.0, 10.497171581018987),
        (110.0, 7.325350047818462),
        (120.0, 5.111775416899095),
        (130.0, 3.628389038725177),
        (140.0, 2.6527289651379578),
    ] {
        let kind = if k < 100.0 { OptionType::Put } else { OptionType::Call };
        let id = format!("ref-{k}");
        let spec = EuropeanOption::new(id.clone(), 7, o.pair().clone(), kind, k, o.expiry_unix_ms(), 0.25)?;
        let usd = |x| Money::new(x, o.pair().quote().clone());
        let quote = OptionQuote { instrument_id: id, unit: PremiumUnit::PerBaseUnit, bid: usd(p - 0.1)?, ask: usd(p + 0.1)?, ..q.clone() };
        quotes.push((spec, quote));
    }
    Ok((fit, quotes))
}
