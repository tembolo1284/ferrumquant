#![cfg(feature = "instruments")]
use fq_commod_core::{CommodError, Commodity, ContractMonth, CurveInterpolation, FuturesCurve, FuturesOption, FuturesQuote, Hub, Unit};
use fq_core::{
    math::OptionType,
    time::{Date, DayCount},
};
use fq_fx::{Currency, CurrencyPair, FxMarket, FxVanilla, PremiumCurrency};
use fq_gpu::{
    Backend, Execution, McConfig, Pricer, Settings,
    instruments::{Denomination, InstrumentError, PreparedOption},
};
use fq_rates::curve::DiscountCurve;

fn date(y: i32, m: u32, d: u32) -> Date {
    Date::from_ymd(y, m, d).expect("date")
}

fn curve(day: Date, rate: f64) -> DiscountCurve {
    DiscountCurve::flat(day, rate, date(2040, 1, 1)).expect("discount curve")
}

fn futures(day: Date) -> (FuturesOption, FuturesCurve, DiscountCurve) {
    let month = ContractMonth::new(2027, 2).expect("month");
    let f = FuturesCurve::new(Hub::new("WTI", Commodity::Crude, Unit::Barrel), day, vec![FuturesQuote::new(month, 71.0)], CurveInterpolation::Linear)
        .expect("futures curve");

    let o = FuturesOption::new(OptionType::Call, month, 70.0, date(2027, 1, 14), 1000.0).expect("option");

    (o, f, curve(day, -0.01))
}

fn fx(day: Date) -> (FxVanilla, FxMarket) {
    let pair: CurrencyPair = "EURUSD".parse().expect("pair");
    let market = FxMarket::new(pair, day, 1.175, curve(day, 0.02), curve(day, -0.01)).expect("FX market");

    let option =
        FxVanilla::new(pair, OptionType::Put, 1.19, date(2027, 5, 10), date(2027, 5, 12), 1e6).expect("FX option").with_premium_currency(PremiumCurrency::Base);

    (option, market)
}

fn engine(backend: Backend) -> Pricer {
    Pricer::new(Settings { backend, ..Settings::default() }).expect("pricer")
}

fn check(backend: Backend) {
    let day = date(2026, 11, 9);
    let (fo, futures, discount) = futures(day);
    let (xo, market) = fx(day);

    let f = PreparedOption::futures_with_vol(&fo, &futures, &discount, 0.3, DayCount::Act365Fixed, -2.0).expect("prepare futures");

    let x = PreparedOption::fx_with_vol(&xo, &market, 0.12, 1.5).expect("prepare FX");

    let expected_f = fo.value_with_vol(&futures, 0.3, &discount, DayCount::Act365Fixed).expect("Black futures").pv * -2.0;

    let expected_x = xo.value(&market, 0.12).expect("GK reference");

    assert!((f.analytic_quote_pv().expect("reference") - expected_f).abs() < 1e-8);
    assert!((x.analytic_quote_pv().expect("reference") - expected_x.pv_quote * 1.5).abs() < 1e-8);

    let mut p = engine(backend);
    let cfg = McConfig::default();

    let rows = p.price_instruments(&[f.clone(), x.clone()], cfg).expect("instrument batch");
    let units = p.price_batch(&[f.model(), x.model()], cfg).expect("per-unit replay");

    for ((o, r), unit) in [f, x].iter().zip(&rows).zip(units) {
        assert_eq!(r.per_unit.price.to_bits(), unit.price.to_bits());
        assert_eq!(r.quote.value.to_bits(), (unit.price * o.quantity()).to_bits());
        assert_eq!(r.quote.standard_error.to_bits(), (unit.standard_error * o.quantity().abs()).to_bits());
        assert!((r.quote.value - o.analytic_quote_pv().expect("analytic")).abs() <= 6.0 * r.quote.standard_error + 1e-8);
    }

    assert!(rows[0].quote.value < 0.0);
    assert!(rows[0].quote.standard_error > 0.0);
    assert!(rows[0].fx.is_none());

    let amounts = rows[1].fx.expect("FX currencies");
    assert_eq!(amounts.quote_currency, Currency::USD);
    assert_eq!(amounts.base_currency, Currency::EUR);
    assert_eq!(amounts.premium_currency, Currency::EUR);
    assert_eq!(amounts.base.value.to_bits(), (rows[1].quote.value / market.spot()).to_bits());
    assert_eq!(amounts.base.standard_error.to_bits(), (rows[1].quote.standard_error / market.spot()).to_bits());
    assert_eq!(amounts.premium.value.to_bits(), amounts.base.value.to_bits());
    assert!((amounts.base.value - expected_x.pv_base * 1.5).abs() < 6.0 * amounts.base.standard_error + 1e-8);

    if backend == Backend::Cuda {
        assert!(rows.iter().all(|r| { r.per_unit.actual == Execution::Cuda && r.per_unit.fallback.is_none() }));
    }

    p.close().expect("cleanup");
}

#[test]
fn rust_instruments_match_existing_analytical_pricers_and_scale_once() {
    check(Backend::RustCpu);
}

#[test]
fn fx_uses_delivery_discount_and_expiry_time() {
    let (option, market) = fx(date(2026, 11, 9));
    let p = PreparedOption::fx_with_vol(&option, &market, 0.12, 1.0).expect("prepare");

    assert_eq!(p.payment_date(), option.delivery());
    assert_eq!(p.expiry(), option.expiry());

    let m = p.model();
    assert_eq!(m.forward.to_bits(), market.forward(option.delivery()).expect("forward").to_bits());
    assert_eq!(m.discount.to_bits(), market.discount(Currency::USD, option.delivery()).expect("delivery DF").to_bits());
    assert!((m.expiry - f64::from(option.expiry() - market.trade_date()) / 365.0).abs() < 1e-14);
    assert!(m.discount > 1.0);
    assert!((m.discount - market.discount(Currency::USD, option.expiry()).expect("expiry DF")).abs() > 1e-6);
}

#[test]
fn invalid_instruments_and_mixed_snapshots_are_rejected() {
    let day = date(2026, 11, 9);
    let (mut o, f, d) = futures(day);

    assert!(matches!(
        PreparedOption::futures_with_vol(&o, &f, &curve(date(2026, 11, 10), 0.04), 0.3, DayCount::Act365Fixed, 1.0),
        Err(InstrumentError::ReferenceDate { .. })
    ));

    o.quantity = -1.0;
    assert!(PreparedOption::futures_with_vol(&o, &f, &d, 0.3, DayCount::Act365Fixed, 1.0).is_err());

    o.quantity = 1000.0;
    o.expiry = day;
    assert!(matches!(
        PreparedOption::futures_with_vol(&o, &f, &d, 0.3, DayCount::Act365Fixed, 1.0),
        Err(InstrumentError::Commodity(CommodError::Expired { .. }))
    ));

    let (x, market) = fx(day);
    let reversed = CurrencyPair::direct(Currency::USD, Currency::EUR).expect("reverse pair");
    let wrong = FxVanilla::new(reversed, x.kind(), x.strike(), x.expiry(), x.delivery(), 1e6).expect("wrong pair");

    assert!(matches!(PreparedOption::fx_with_vol(&wrong, &market, 0.12, 1.0), Err(InstrumentError::PairMismatch { .. })));
    assert!(PreparedOption::fx_with_vol(&x, &market, f64::NAN, 1.0).is_err());
    assert!(PreparedOption::fx_with_vol(&x, &market, 0.12, f64::INFINITY).is_err());

    let first = PreparedOption::fx_with_vol(&x, &market, 0.12, 1.0).expect("first snapshot");
    let (x2, market2) = fx(date(2026, 11, 10));
    let second = PreparedOption::fx_with_vol(&x2, &market2, 0.12, 1.0).expect("second snapshot");

    assert!(matches!(engine(Backend::RustCpu).price_instruments(&[first, second], McConfig::default()), Err(InstrumentError::MixedValuationDates)));
}

#[test]
fn zero_position_quote_premium_and_owned_snapshot() {
    let (x, market) = fx(date(2026, 11, 9));
    let x = x.with_premium_currency(PremiumCurrency::Quote);
    let snapshot = PreparedOption::fx_with_vol(&x, &market, 0.12, 0.0).expect("zero position");

    let changed = market.with_spot(1.3).expect("new market");
    assert!((snapshot.model().forward - changed.forward(x.delivery()).expect("changed forward")).abs() > 0.1);

    match snapshot.denomination() {
        Denomination::Fx { pair, .. } => assert_eq!(*pair, market.pair()),
        _ => panic!("FX expected"),
    }

    let long = PreparedOption::fx_with_vol(&x, &market, 0.12, 2.0).expect("long FX");
    let short = PreparedOption::fx_with_vol(&x, &market, 0.12, -2.0).expect("short FX");

    let paired = engine(Backend::RustCpu).price_instruments(&[long, short], McConfig { payoff_paths: 1024, ..McConfig::default() }).expect("signed FX");

    assert_eq!(paired[1].quote.value.to_bits(), (-paired[0].quote.value).to_bits());
    assert_eq!(paired[1].quote.standard_error.to_bits(), paired[0].quote.standard_error.to_bits());

    let r = engine(Backend::RustCpu).price_instruments(&[snapshot], McConfig { payoff_paths: 1024, ..McConfig::default() }).expect("zero")[0].clone();

    assert!(r.quote.value.abs() < f64::EPSILON && r.quote.standard_error <= 0.0);
    let amounts = r.fx.expect("FX");
    assert_eq!(amounts.premium_currency, Currency::USD);
    assert_eq!(amounts.premium.value.to_bits(), r.quote.value.to_bits());
}

#[test]
fn output_overflow_fails_the_whole_result() {
    let day = date(2026, 11, 9);
    let (x, market) = fx(day);

    let snapshot = PreparedOption::fx_with_vol(&x, &market, 1e200, 1.0).expect("finite but unusable volatility");
    assert!(engine(Backend::RustCpu).price_instruments(&[snapshot], McConfig { payoff_paths: 4, ..McConfig::default() }).is_err());
    assert!(PreparedOption::fx_with_vol(&x, &market, 0.12, f64::MAX).is_err());

    let (o, _, _) = futures(day);
    let huge = FuturesCurve::new(Hub::new("WTI", Commodity::Crude, Unit::Barrel), day, vec![FuturesQuote::new(o.contract, 1e308)], CurveInterpolation::Linear)
        .expect("huge but finite curve");

    let scaled = PreparedOption::futures_with_vol(&o, &huge, &curve(day, 0.0), 0.0, DayCount::Act365Fixed, 1.0).expect("finite inputs");
    let good = PreparedOption::fx_with_vol(&x, &market, 0.12, 1.0).expect("good row");

    assert!(matches!(
        engine(Backend::RustCpu).price_instruments(&[good, scaled], McConfig { payoff_paths: 4, ..McConfig::default() }),
        Err(InstrumentError::Position)
    ));
}

#[cfg(feature = "native")]
#[test]
fn native_cpu_instruments_match_existing_pricers() {
    check(Backend::NativeCpu);
}

#[cfg(feature = "native")]
#[test]
#[ignore = "requires a CUDA-enabled cuPricer library and working NVIDIA GPU"]
fn cuda_instruments_match_existing_pricers() {
    check(Backend::Cuda);
}

#[test]
fn prepared_snapshots_are_shareable_without_sharing_native_handles() {
    fn shareable<T: Send + Sync>() {}
    shareable::<PreparedOption>();
}
