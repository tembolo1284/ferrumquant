use fq_commod_core::{Commodity, ContractMonth, CurveInterpolation, FuturesCurve, FuturesOption, FuturesQuote, Hub, Unit};
use fq_core::{
    math::OptionType,
    time::{Date, DayCount},
};
use fq_fx::{CurrencyPair, FxMarket, FxVanilla, PremiumCurrency};
use fq_gpu::{Backend, McConfig, Pricer, Settings, instruments::PreparedOption};
use fq_rates::curve::DiscountCurve;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let backend = match std::env::args().nth(1).as_deref().unwrap_or("auto") {
        "rust" => Backend::RustCpu,
        "cpu" => Backend::NativeCpu,
        "cuda" => Backend::Cuda,
        "auto" => Backend::Auto,
        _ => return Err("Use rust, cpu, cuda or auto".into()),
    };
    if std::env::args().len() > 2 {
        return Err("Only one backend argument is accepted".into());
    }

    let today = Date::from_ymd(2026, 11, 9)?;
    let horizon = Date::from_ymd(2040, 1, 1)?;
    let usd = DiscountCurve::flat(today, 0.04, horizon)?;
    let eur = DiscountCurve::flat(today, 0.02, horizon)?;

    let month = ContractMonth::new(2027, 2)?;
    let future = FuturesCurve::new(Hub::new("WTI", Commodity::Crude, Unit::Barrel), today, vec![FuturesQuote::new(month, 71.0)], CurveInterpolation::Linear)?;
    let future_option = FuturesOption::new(OptionType::Call, month, 70.0, Date::from_ymd(2027, 1, 14)?, 1000.0)?;

    let pair: CurrencyPair = "EURUSD".parse()?;
    let fx_market = FxMarket::new(pair, today, 1.175, eur, usd.clone())?;
    let fx_option = FxVanilla::new(pair, OptionType::Put, 1.19, Date::from_ymd(2027, 5, 10)?, Date::from_ymd(2027, 5, 12)?, 1e6)?
        .with_premium_currency(PremiumCurrency::Base);

    let prepared = [
        PreparedOption::futures_with_vol(&future_option, &future, &usd, 0.3, DayCount::Act365Fixed, -2.0)?,
        PreparedOption::fx_with_vol(&fx_option, &fx_market, 0.12, 1.5)?,
    ];

    let references = [future_option.value_with_vol(&future, 0.3, &usd, DayCount::Act365Fixed)?.pv * -2.0, fx_option.value(&fx_market, 0.12)?.pv_quote * 1.5];

    let mut pricer = Pricer::new(Settings { backend, ..Settings::default() })?;
    let rows = pricer.price_instruments(&prepared, McConfig::default())?;

    let labels = ["WTI-European", "EURUSD-European"];
    let quote_units = ["commodity-quote", "USD"];
    println!("label,quote_units,quote_pv,quote_se,analytical_quote_pv,requested,actual,rng,fallback");

    for (i, (row, reference)) in rows.iter().zip(references).enumerate() {
        println!(
            "{},{},{:.8},{:.8},{reference:.8},{:?},{:?},{:?},{:?}",
            labels[i],
            quote_units[i],
            row.quote.value,
            row.quote.standard_error,
            row.per_unit.requested,
            row.per_unit.actual,
            row.per_unit.rng,
            row.per_unit.fallback
        );

        if (row.quote.value - reference).abs() > 6.0 * row.quote.standard_error + 1e-8 {
            return Err("instrument reference outside diagnostic allowance".into());
        }

        if let Some(fx) = row.fx {
            eprintln!(
                "row={i} quote={} base={} base_pv={:.8} premium={} premium_pv={:.8}",
                fx.quote_currency, fx.base_currency, fx.base.value, fx.premium_currency, fx.premium.value
            );
        }
    }

    pricer.close()?;
    Ok(())
}
