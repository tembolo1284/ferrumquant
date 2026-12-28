use ZeroBidPolicy::Reject;
use approx::assert_abs_diff_eq;
use fq_crypto::*;
#[path = "../fixtures/smooth_smile.rs"]
mod data;
use data::{basis, paired, sample};
type Test = Result<(), OptionError>;

fn chain() -> Result<OptionChain, OptionError> {
    let (f, q) = sample()?;
    calibrate_option_chain(&f, &q, Reject, 3.0)
}

#[test]
fn reference_weights_and_replay() -> Test {
    let (f, mut q) = sample()?;
    let s = fit_smooth_smile(&chain()?, basis())?;
    for (x, y) in s.weights().into_iter().zip([0.4, 0.45, 0.15]) {
        assert_abs_diff_eq!(x, y, epsilon = 1e-10);
    }
    assert!(s.scaled_rms() < 1e-9 && s.residuals().iter().all(|r| r.outside == 0.0));
    q.reverse();
    assert_eq!(s, fit_smooth_smile(&calibrate_option_chain(&f, &q, Reject, 3.0)?, s.basis())?);
    Ok(())
}

#[test]
fn held_out_call_and_inversion() -> Test {
    let s = fit_smooth_smile(&chain()?, basis())?;
    let linear = s.chain().mid.smile.as_ref().expect("mid");
    assert_abs_diff_eq!(s.call_price(115.0)?.amount(), 6.112408186959562, epsilon = 1e-10);
    assert_abs_diff_eq!(linear.call_price(115.0)?.amount(), 6.218562732358778, epsilon = 1e-9);
    assert_abs_diff_eq!(s.volatility(115.0)?, 0.32534964, epsilon = 1e-8);
    Ok(())
}

#[test]
fn vertical_bounds_convexity_and_smooth_join() -> Test {
    let s = fit_smooth_smile(&chain()?, basis())?;
    let p = |k| s.call_price(k).expect("price").amount();
    let mut last = -0.8;
    for i in 0..280 {
        let k = 70.0 + 0.25 * f64::from(i);
        let slope = 4.0 * (p(k + 0.25) - p(k));
        assert!(slope >= last && slope <= 0.0);
        last = slope;
    }
    let h = 1e-4;
    assert!((p(100.0 + h) - 2.0 * p(100.0) + p(100.0 - h)).abs() / h < 1e-5);
    Ok(())
}

#[test]
fn both_sides_of_parity_and_native_units() -> Test {
    let (f, q) = paired::chain()?;
    let s = fit_smooth_smile(&calibrate_option_chain(&f, &q, Reject, 3.0)?, basis())?;
    assert_eq!(s.residuals().len(), 5);
    let r = &s.residuals()[1];
    assert_eq!(r.instrument_id, "P80");
    assert_abs_diff_eq!(r.mid, 4.0, epsilon = 1e-12);
    assert_abs_diff_eq!(s.residuals()[0].fitted - r.fitted, 16.0, epsilon = 1e-10);
    let v = s.value(&s.chain().rows[1].option, -2.0)?;
    assert_abs_diff_eq!(v.quote_value.amount(), -r.fitted, epsilon = 1e-9);
    assert_abs_diff_eq!(v.settlement_value.amount(), -r.fitted / 80.0, epsilon = 1e-9);
    Ok(())
}

#[test]
fn spread_weight_and_locked_floor() -> Test {
    let (f, mut q) = sample()?;
    let mut run = |width: f64| -> Result<SmoothSmile, OptionError> {
        let usd = |x| Money::new(x, Asset::new("USD")?);
        q[3].1.bid = usd(10.7 - width)?;
        q[3].1.ask = usd(10.7 + width)?;
        fit_smooth_smile(&calibrate_option_chain(&f, &q, Reject, 3.0)?, basis())
    };
    let wide = run(0.5)?;
    let locked = run(0.0)?;
    let r = &locked.residuals()[3];
    assert!(r.error.abs() < wide.residuals()[3].error.abs());
    assert_abs_diff_eq!(r.scaled_error, r.error / 0.01, epsilon = 1e-12);
    assert_abs_diff_eq!(r.outside, r.error.abs(), epsilon = 1e-12);
    assert!(r.outside > 0.0);
    Ok(())
}

#[test]
fn edge_optimum() -> Test {
    let s = fit_smooth_smile(&chain()?, SmileBasis { core_vol: 0.15, wide_vol: 0.4, shift: 0.12, ..basis() })?;
    assert_abs_diff_eq!(s.weights()[0], 0.0, epsilon = 1e-12);
    assert_abs_diff_eq!(s.weights()[1], 0.4854254779368069, epsilon = 1e-10);
    assert!(s.residuals().iter().any(|r| r.outside > 0.0));
    Ok(())
}

#[test]
fn vertex_and_iv_cap() -> Test {
    let (f, q) = sample()?;
    let c = calibrate_option_chain(&f, &q, Reject, 0.5)?;
    let s = fit_smooth_smile(&c, SmileBasis { core_vol: 0.65, wide_vol: 0.8, ..basis() })?;
    assert_abs_diff_eq!(s.weights()[0], 1.0, epsilon = 1e-12);
    assert!(s.call_price(100.0).is_ok() && s.volatility(100.0).is_err());
    Ok(())
}

#[test]
fn closed_range_only() -> Test {
    let s = fit_smooth_smile(&chain()?, basis())?;
    for k in [69.99, 140.01, f64::NAN, f64::INFINITY, -1.0] {
        assert!(s.call_price(k).is_err());
    }
    assert!(s.volatility(70.0)? > 0.0 && s.volatility(140.0)? > 0.0);
    Ok(())
}

#[test]
fn broken_evidence() -> Test {
    let mut c = chain()?;
    c.rows[0].mid.quote_per_contract += 0.01;
    assert!(fit_smooth_smile(&c, basis()).is_err());
    Ok(())
}

#[test]
fn invalid_or_unidentifiable_basis() -> Test {
    let c = chain()?;
    let b = basis();
    for invalid in [
        SmileBasis { core_vol: 0.0, ..b },
        SmileBasis { wide_vol: 0.2, ..b },
        SmileBasis { shift: 1.0, ..b },
        SmileBasis { shift: 1e-15, ..b },
        SmileBasis { floor: f64::NAN, ..b },
        SmileBasis { floor: 0.0, ..b },
    ] {
        assert!(fit_smooth_smile(&c, invalid).is_err());
    }
    Ok(())
}

#[test]
fn reject_two_strikes() -> Test {
    let (f, q) = sample()?;
    let c = calibrate_option_chain(&f, &q[..2], Reject, 3.0)?;
    assert!(c.mid.smile.is_some() && fit_smooth_smile(&c, basis()).is_err());
    Ok(())
}

#[test]
fn refuse_disjoint_parity_bands() -> Test {
    let (f, mut q) = paired::chain()?;
    q[3].1.bid = Money::new(24.0, Asset::new("USD")?)?;
    q[3].1.ask = q[3].1.bid.clone();
    let c = calibrate_option_chain(&f, &q, Reject, 3.0)?;
    assert!(c.mid.smile.is_none() && fit_smooth_smile(&c, basis()).is_err());
    Ok(())
}
