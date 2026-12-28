use OptionType::{Call, Put};
use fq_crypto::*;
#[path = "option_quote.rs"]
mod atm;

pub type Input = (EuropeanOption, OptionQuote);

pub fn chain() -> Result<(ForwardCalibration, Vec<Input>), OptionError> {
    let (fit, o, q) = atm::fixture()?;
    let mut inputs = Vec::new();
    for (id, kind, k, b, a) in [
        ("C130", Call, 130.0, 3.0, 5.0),
        ("P80", Put, 80.0, 3.0, 5.0),
        ("C100", Call, 100.0, 9.0, 11.0),
        ("C80", Call, 80.0, 19.0, 21.0),
        ("P100", Put, 100.0, 9.0, 11.0),
    ] {
        let coin = kind == Put;
        let m = if coin { 0.5 } else { 0.25 };
        let spec = EuropeanOption::new(id, 7, o.pair().clone(), kind, k, o.expiry_unix_ms(), m)?.with_settlement(if coin {
            OptionSettlement::Base
        } else {
            OptionSettlement::Quote
        });
        let price = |x| if coin { Money::new(x * m / 80.0, o.pair().base().clone()) } else { Money::new(x, o.pair().quote().clone()) };
        inputs.push((
            spec,
            OptionQuote {
                instrument_id: id.into(),
                unit: if coin { PremiumUnit::PerContract } else { PremiumUnit::PerBaseUnit },
                bid: price(b)?,
                ask: price(a)?,
                ..q.clone()
            },
        ));
    }
    Ok((fit, inputs))
}
