use StrikeRegion::{InRange, LeftWing, RightWing};
use WingPolicy::{MixtureTo, Reject};
use approx::assert_abs_diff_eq;
use fq_crypto::*;
#[path = "../fixtures/smooth_smile.rs"]
mod data;
type Test = Result<(), OptionError>;

fn fit(cap: f64) -> Result<SmoothSmile, OptionError> {
    let (f, q) = data::sample()?;
    fit_smooth_smile(&calibrate_option_chain(&f, &q, ZeroBidPolicy::Reject, cap)?, data::basis())
}
fn option(s: &SmoothSmile, k: f64, kind: OptionType) -> Result<EuropeanOption, OptionError> {
    let m = &s.chain().market;
    EuropeanOption::new("wing", 1, m.spot().pair().clone(), kind, k, m.carry().expiry_unix_ms(), 0.25)
}

#[test]
fn default_rejects_all_outside_queries() -> Test {
    let s = fit(3.0)?;
    assert_eq!(WingPolicy::default(), Reject);
    let v = s.with_wings(Reject, Reject)?;
    assert_eq!(v.limits(), (70.0, 140.0));
    for k in [f64::from_bits(70f64.to_bits() - 1), f64::from_bits(140f64.to_bits() + 1)] {
        let o = option(&s, k, OptionType::Put)?;
        assert!(s.call_price(k).is_err() && s.volatility(k).is_err() && s.value(&o, 0.0).is_err());
        assert!(v.region(k).is_err() && v.call_price(k).is_err() && v.volatility(k).is_err() && v.value(&o, 1.0).is_err());
    }
    Ok(())
}

#[test]
fn independent_inclusive_limits() -> Test {
    let s = fit(3.0)?;
    let l = s.with_wings(MixtureTo(50.0), Reject)?;
    let r = s.with_wings(Reject, MixtureTo(180.0))?;
    assert_eq!(l.limits(), (50.0, 140.0));
    assert_eq!(r.limits(), (70.0, 180.0));
    assert_eq!(l.region(50.0)?, LeftWing);
    assert_eq!(r.region(180.0)?, RightWing);
    assert!(l.volatility(50.0)? > 0.0 && r.volatility(180.0)? > 0.0);
    assert!(l.call_price(141.0).is_err() && r.call_price(69.0).is_err());
    assert!(l.call_price(f64::from_bits(50f64.to_bits() - 1)).is_err());
    assert!(r.call_price(f64::from_bits(180f64.to_bits() + 1)).is_err());
    Ok(())
}

#[test]
fn invalid_limits_and_queries() -> Test {
    let s = fit(3.0)?;
    let v = s.with_wings(MixtureTo(40.0), MixtureTo(200.0))?;
    for k in [-1.0, 0.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(s.with_wings(MixtureTo(k), Reject).is_err());
        assert!(s.with_wings(Reject, MixtureTo(k)).is_err());
        assert!(v.region(k).is_err() && v.call_price(k).is_err() && v.volatility(k).is_err());
    }
    for k in [70.0, 100.0, 140.0] {
        assert!(s.with_wings(MixtureTo(k), MixtureTo(200.0)).is_err());
        assert!(s.with_wings(MixtureTo(40.0), MixtureTo(k)).is_err());
    }
    Ok(())
}

#[test]
fn original_fit_and_closed_interval_are_unchanged() -> Test {
    let s = fit(3.0)?;
    let saved = s.clone();
    let v = s.with_wings(MixtureTo(40.0), MixtureTo(200.0))?;
    for k in [70.0, 95.5, 115.0, 140.0] {
        let o = option(&s, k, OptionType::Call)?;
        assert_eq!(v.region(k)?, InRange);
        assert_eq!(s.call_price(k)?, v.call_price(k)?);
        assert_eq!(s.volatility(k)?.to_bits(), v.volatility(k)?.to_bits());
        assert_eq!(s.value(&o, -2.0)?, v.value(&o, -2.0)?);
    }
    assert!(v.call_price(55.0).is_ok() && s.call_price(55.0).is_err());
    assert_eq!(s, saved);
    Ok(())
}

#[test]
fn independent_wing_references() -> Test {
    let s = fit(3.0)?;
    let v = s.with_wings(MixtureTo(40.0), MixtureTo(200.0))?;
    // Normal CDF and bisection with known weights, independent of the Rust fit.
    for (k, p, iv) in [(50.0, 40.68743882754529, 0.45292366857654), (180.0, 1.037378691578963, 0.37826060750476)] {
        let call = v.call_price(k)?;
        assert_eq!(call.currency().code(), "USD");
        assert_abs_diff_eq!(call.amount(), p, epsilon = 1e-10);
        assert_abs_diff_eq!(v.volatility(k)?, iv, epsilon = 1e-9);
    }
    Ok(())
}

#[test]
fn both_joins_preserve_price_iv_and_slope() -> Test {
    let s = fit(3.0)?;
    let v = s.with_wings(MixtureTo(40.0), MixtureTo(200.0))?;
    for k in [70.0, 140.0] {
        let h = 1e-4;
        let mid = s.call_price(k)?.amount();
        let a = v.call_price(k - h)?.amount();
        let b = v.call_price(k + h)?.amount();
        assert!((a - mid).abs() <= 0.8 * h && (b - mid).abs() <= 0.8 * h);
        assert_abs_diff_eq!((mid - a) / h, (b - mid) / h, epsilon = 1e-5);
        for x in [k - h, k + h] {
            assert_abs_diff_eq!(v.volatility(x)?, s.volatility(k)?, epsilon = 1e-6);
        }
    }
    Ok(())
}

fn check_shape(s: &SmoothSmile) -> Test {
    let v = s.with_wings(MixtureTo(40.0), MixtureTo(200.0))?;
    let (mut last_k, mut last_p, mut slope) = (0.0, 80.0, -0.8);
    for i in 0..=640 {
        let k = 40.0 + 0.25 * f64::from(i);
        let p = v.call_price(k)?.amount();
        assert!(p >= 0.8 * (100.0 - k).max(0.0) && p < 80.0);
        let next = (p - last_p) / (k - last_k);
        assert!((-0.8 - 1e-10..=1e-10).contains(&next) && next + 1e-10 >= slope);
        (last_k, last_p, slope) = (k, p, next);
    }
    Ok(())
}

#[test]
fn bounds_vertical_spreads_and_convexity() -> Test {
    check_shape(&fit(3.0)?)
}

#[test]
fn constrained_edge_and_vertex_also_preserve_shape() -> Test {
    let s = fit(3.0)?;
    for (core_vol, wide_vol, shift) in [(0.15, 0.4, 0.12), (0.65, 0.8, 0.18)] {
        let x = fit_smooth_smile(s.chain(), SmileBasis { core_vol, wide_vol, shift, ..data::basis() })?;
        assert!(x.weights().contains(&0.0));
        check_shape(&x)?;
    }
    Ok(())
}

#[test]
fn parity_settlement_and_frozen_iv_greeks() -> Test {
    let s = fit(3.0)?;
    let v = s.with_wings(MixtureTo(40.0), MixtureTo(200.0))?;
    for k in [50.0, 180.0] {
        let call = option(&s, k, OptionType::Call)?;
        let put = option(&s, k, OptionType::Put)?.with_settlement(OptionSettlement::Base);
        let c = v.value(&call, -8.0)?;
        let p = v.value(&put, -8.0)?;
        assert_eq!(p, s.chain().market.value(&put, v.volatility(k)?, -8.0)?);
        assert_eq!(p.settlement_value.currency().code(), "BTC");
        assert_eq!(p.quote_value.currency().code(), "USD");
        assert_abs_diff_eq!(c.quote_value.amount(), -2.0 * v.call_price(k)?.amount(), epsilon = 1e-9);
        assert_abs_diff_eq!(c.quote_value.amount() - p.quote_value.amount(), -1.6 * (100.0 - k), epsilon = 1e-9);
        assert_abs_diff_eq!(p.settlement_value.amount() * 80.0, p.quote_value.amount(), epsilon = 1e-10);
    }
    Ok(())
}

#[test]
fn pair_expiry_and_quantity_stay_checked() -> Test {
    let s = fit(3.0)?;
    let v = s.with_wings(Reject, MixtureTo(200.0))?;
    let o = option(&s, 180.0, OptionType::Call)?;
    for (code, dt) in [("USDC", 0), ("USDT", 0), ("EUR", 0), ("USD", 1)] {
        let pair = AssetPair::new(Asset::new("BTC")?, Asset::new(code)?)?;
        let bad = EuropeanOption::new("bad", 1, pair, o.kind(), o.strike(), o.expiry_unix_ms() + dt, 1.0)?;
        assert!(v.value(&bad, 0.0).is_err());
    }
    assert!(v.value(&o, f64::NAN).is_err());
    assert!(v.value(&option(&s, 201.0, OptionType::Call)?, 0.0).is_err());
    Ok(())
}

#[test]
fn wing_prices_do_not_expand_the_iv_bracket() -> Test {
    let s = fit(0.4)?;
    let v = s.with_wings(MixtureTo(50.0), MixtureTo(240.0))?;
    for k in [50.0, 240.0] {
        assert!(v.call_price(k).is_ok() && v.volatility(k).is_err());
        assert!(v.value(&option(&s, k, OptionType::Put)?, 1.0).is_err());
    }
    Ok(())
}

#[test]
fn collapsed_tails_never_produce_a_zero_iv_valuation() -> Test {
    let s = fit(3.0)?;
    let v = s.with_wings(MixtureTo(1e-20), MixtureTo(1e20))?;
    for k in [1e-20, 1e20] {
        assert!(v.call_price(k).is_err());
    }
    assert!(v.call_price(10000.0)?.amount() > 0.0);
    assert!(v.volatility(10000.0).is_err());
    assert!(v.value(&option(&s, 10000.0, OptionType::Call)?, 1.0).is_err());
    Ok(())
}
