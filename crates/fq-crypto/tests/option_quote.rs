use IvOutcome::*;
use ZeroBidPolicy::*;
use approx::assert_abs_diff_eq;
use fq_crypto::*;
#[path = "../fixtures/option_quote.rs"]
mod data;
use data::fixture;

fn money(x: f64, code: &str) -> Money {
    Money::new(x, Asset::new(code).expect("asset")).expect("money")
}

fn solved(p: IvPoint, expected: f64) {
    let Solved { volatility, residual } = p.outcome else { panic!("{p:?}") };
    assert_abs_diff_eq!(volatility, expected, epsilon = 1e-10);
    assert!(residual.abs() < 1e-10);
}

type Test = Result<(), OptionError>;

#[test]
fn atm_erf_reference_and_replay() -> Test {
    let (f, o, q) = fixture()?;
    let r = calibrate_option_quote(&f, &o, &q, Reject, 3.0)?;
    assert_eq!(r.calibration, f);
    assert_eq!(r.observation, q);
    assert_eq!(r.option, o);
    assert_eq!(r, calibrate_option_quote(&r.calibration, &r.option, &r.observation, r.zero_bid, r.max_volatility)?);
    assert_abs_diff_eq!(r.upper, 20.0, epsilon = 1e-12);
    solved(r.bid, 0.2);
    solved(r.mid, 0.6784897119153098);
    solved(r.ask, 1.2);
    Ok(())
}

#[test]
fn currency_and_multiplier_are_independent_of_settlement() -> Test {
    let (f, o, mut q) = fixture()?;
    for (code, unit, divisor) in [
        ("USD", PremiumUnit::PerContract, 1.0),
        ("USD", PremiumUnit::PerBaseUnit, 0.25),
        ("BTC", PremiumUnit::PerContract, 80.0),
        ("BTC", PremiumUnit::PerBaseUnit, 20.0),
    ] {
        q.unit = unit;
        q.bid = money(1.5931134910811593 / divisor, code);
        q.ask = q.bid.clone();
        for style in [OptionSettlement::Base, OptionSettlement::Quote] {
            let r = calibrate_option_quote(&f, &o.clone().with_settlement(style), &q, Reject, 3.0)?;
            solved(r.bid, 0.2);
            assert_eq!(r.bid, r.mid);
            assert_eq!(r.ask, r.mid);
        }
    }
    Ok(())
}

#[test]
fn put_bounds_and_one_unsolved_side() -> Test {
    let (f, o, mut q) = fixture()?;
    let put = EuropeanOption::new("put", 7, o.pair().clone(), OptionType::Put, 120.0, o.expiry_unix_ms(), 0.25)?;
    q.instrument_id = "put".into();
    q.bid = money(3.0, "USD");
    q.ask = money(5.0, "USD");
    let r = calibrate_option_quote(&f, &put, &q, Reject, 3.0)?;
    assert_eq!(r.bid.outcome, BelowIntrinsic);
    assert!(matches!(r.mid.outcome, Minimum { .. }));
    assert!(matches!(r.ask.outcome, Solved { .. }));
    assert_abs_diff_eq!(r.lower, 4.0, epsilon = 1e-12);
    assert_abs_diff_eq!(r.upper, 24.0, epsilon = 1e-12);
    q.ask = money(r.upper, "USD");
    assert_eq!(calibrate_option_quote(&f, &put, &q, Reject, 3.0)?.ask.outcome, AtOrAboveUpper);
    Ok(())
}

#[test]
fn zero_bid_requires_opt_in_and_zero_ask_is_invalid() -> Test {
    let (f, o, mut q) = fixture()?;
    q.bid = money(0.0, "USD");
    assert!(calibrate_option_quote(&f, &o, &q, Reject, 3.0).is_err());
    let r = calibrate_option_quote(&f, &o, &q, Allow, 3.0)?;
    assert!(matches!(r.bid.outcome, Minimum { .. }));
    assert!(matches!(r.mid.outcome, Solved { .. }));
    q.ask = q.bid.clone();
    assert!(calibrate_option_quote(&f, &o, &q, Allow, 3.0).is_err());
    Ok(())
}

#[test]
fn search_limit_is_separate_from_price_bounds() -> Test {
    let (f, o, mut q) = fixture()?;
    let r = calibrate_option_quote(&f, &o, &q, Reject, 0.9)?;
    solved(r.mid, 0.6784897119153098);
    assert_eq!(r.ask.outcome, SearchLimit);
    q.ask = money(21.0, "USD");
    assert_eq!(calibrate_option_quote(&f, &o, &q, Reject, 0.9)?.ask.outcome, AtOrAboveUpper);
    for cap in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(calibrate_option_quote(&f, &o, &q, Reject, cap).is_err());
    }
    Ok(())
}

#[test]
fn mismatches_crosses_and_corrupt_evidence_fail() -> Test {
    let (mut f, o, q) = fixture()?;
    for bad in [
        OptionQuote { instrument_id: "other".into(), ..q.clone() },
        OptionQuote { specification_version: 6, ..q.clone() },
        OptionQuote { source_id: "bad id".into(), ..q.clone() },
        OptionQuote { bid: money(-1.0, "USD"), ..q.clone() },
        OptionQuote { bid: money(10.0, "USD"), ..q.clone() },
        OptionQuote { ask: money(1.0, "BTC"), ..q.clone() },
        OptionQuote { bid: money(1.0, "USDC"), ask: money(2.0, "USDC"), ..q.clone() },
    ] {
        assert!(calibrate_option_quote(&f, &o, &bad, Allow, 3.0).is_err());
    }
    f.lines[0].quote_discount += 0.01;
    assert!(calibrate_option_quote(&f, &o, &q, Reject, 3.0).is_err());
    Ok(())
}

#[test]
fn window_checks_both_ages_and_clock_order() -> Test {
    let (f, o, mut q) = fixture()?;
    let t = f.window.as_of_unix_ms();
    for (s, r) in [(t - 101, t), (t - 100, t - 21), (t, t - 1), (t, t + 1)] {
        q.times = ObservationTimes { source_unix_ms: s, received_unix_ms: r };
        assert!(calibrate_option_quote(&f, &o, &q, Reject, 3.0).is_err());
    }
    Ok(())
}

#[test]
fn refuse_lost_precision_and_overflow() -> Test {
    let (f, o, mut q) = fixture()?;
    q.unit = PremiumUnit::PerBaseUnit;
    for (b, a) in [(f64::from_bits(1), 1.0), (1.0, 1.0 + f64::EPSILON), (1.0, f64::MAX)] {
        q.bid = money(b, "BTC");
        q.ask = money(a, "BTC");
        assert!(calibrate_option_quote(&f, &o, &q, Allow, 3.0).is_err());
    }
    Ok(())
}

#[path = "support/forward_quotes.rs"]
mod strip;

#[test]
fn interior_expiry_uses_the_rebuilt_strip() -> Test {
    let f = strip::market("BTC", "USD", 100.0);
    let nodes = f.markets.quotes();
    let t = (nodes[0].expiry_unix_ms + nodes[1].expiry_unix_ms) / 2;
    let o = strip::option(&f, t, OptionType::Call, OptionSettlement::Quote);
    let q = OptionQuote {
        instrument_id: o.instrument_id().into(),
        specification_version: o.specification_version(),
        times: f.spot_observation.times(),
        source_id: "fixture".into(),
        unit: PremiumUnit::PerContract,
        bid: money(0.0, "USD"),
        ask: money(8.0, "USD"),
    };
    let r = calibrate_option_quote(&f, &o, &q, Allow, 3.0)?;
    assert_abs_diff_eq!(r.market.forward(), (110.0_f64 * 121.0).sqrt(), epsilon = 1e-10);
    assert_abs_diff_eq!(r.market.carry().quote_discount(), (-0.015_f64).exp(), epsilon = 1e-12);
    assert_eq!(r.bid.outcome, BelowIntrinsic);
    assert!(matches!(r.mid.outcome, Solved { .. }));
    Ok(())
}

#[test]
fn reject_wrong_pair_expiry_and_extrapolation() -> Test {
    let (f, o, q) = fixture()?;
    let other = AssetPair::new(Asset::new("ETH")?, Asset::new("USD")?)?;
    let end = o.expiry_unix_ms();
    for (pair, expiry) in [(other, end), (o.pair().clone(), f.window.as_of_unix_ms()), (o.pair().clone(), end + 1)] {
        let bad = EuropeanOption::new(o.instrument_id(), 7, pair, OptionType::Call, 100.0, expiry, 0.25)?;
        assert!(calibrate_option_quote(&f, &bad, &q, Reject, 3.0).is_err());
    }
    Ok(())
}
