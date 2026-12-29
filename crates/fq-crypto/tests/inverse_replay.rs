use approx::assert_abs_diff_eq;
use fq_crypto::*;
#[path = "../fixtures/inverse_replay.rs"]
mod data;
use data::*;
type Test = Result<(), Error>;

#[test]
fn published_observations_match_independent_bisection() -> Test {
    let expected = [
        [0.55906226811226, 0.62907916188460, 0.68933871366507],
        [0.55910395797462, 0.62870674545396, 0.68938154992163],
        [0.58261775041702, 0.66817757478595, 0.75113255642201],
    ];
    assert_eq!(SAMPLE.lines().count(), 3);
    for (line, want) in SAMPLE.lines().zip(expected) {
        let (cut, t) = parse(line)?;
        let r = check_inverse_iv(&t, cut, AGE)?;
        assert!(!r.mark_outside);
        for (v, x) in r.recovered.into_iter().zip(want) {
            assert_abs_diff_eq!(v, x, epsilon = 1e-9);
        }
        assert!(r.gap_bp.iter().all(|v| v.abs() < 2.0));
    }
    Ok(())
}

fn btc() -> Result<(u64, InverseTick), Error> {
    parse(SAMPLE.lines().next().ok_or("BTC")?)
}

#[test]
fn reference_iv_never_drives_the_solver() -> Test {
    let (cut, mut t) = btc()?;
    let a = check_inverse_iv(&t, cut, AGE)?;
    t.iv_percent[0] += 1.0;
    let b = check_inverse_iv(&t, cut, AGE)?;
    assert_eq!(a.recovered.map(f64::to_bits), b.recovered.map(f64::to_bits));
    assert_abs_diff_eq!(b.gap_bp[0] - a.gap_bp[0], -100.0, epsilon = 1e-10);
    Ok(())
}

#[test]
fn keep_outside_mark_and_reject_crossed_book() -> Test {
    let (cut, mut t) = btc()?;
    t.coin[1] = 0.024;
    assert!(check_inverse_iv(&t, cut, AGE)?.mark_outside);
    t.coin.swap(0, 2);
    assert!(check_inverse_iv(&t, cut, AGE).is_err());
    Ok(())
}

#[test]
fn clock_boundaries_in_microseconds() -> Test {
    let (cut, mut t) = btc()?;
    let limit = t.source_us + AGE;
    let a = check_inverse_iv(&t, cut, AGE)?;
    let b = check_inverse_iv(&t, limit, AGE)?;
    assert_eq!(a.recovered.map(f64::to_bits), b.recovered.map(f64::to_bits));
    assert!(check_inverse_iv(&t, limit + 1, AGE).is_err());
    assert!(check_inverse_iv(&t, cut - 1, AGE).is_err());
    t.received_us = Some(t.source_us - 1);
    assert!(check_inverse_iv(&t, cut, AGE).is_err());
    t.received_us = None;
    assert!(check_inverse_iv(&t, cut, AGE).is_err());
    check_inverse_iv(&t, t.source_us, 0)?;
    Ok(())
}

#[test]
fn reject_bad_prices_rates_and_contracts() -> Test {
    let (cut, t) = btc()?;
    for x in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        let mut u = t.clone();
        u.iv_percent[1] = x;
        assert!(check_inverse_iv(&u, cut, AGE).is_err());
        u = t.clone();
        u.forward = x;
        assert!(check_inverse_iv(&u, cut, AGE).is_err());
        u = t.clone();
        u.coin[1] = x;
        assert!(check_inverse_iv(&u, cut, AGE).is_err());
    }
    let mut u = t.clone();
    u.coin[1] = 1.0;
    assert!(check_inverse_iv(&u, cut, AGE).is_err());
    u.coin[1] = t.option.strike() / t.forward - 1.0;
    assert!(check_inverse_iv(&u, cut, AGE).is_err());
    assert!(check_inverse_iv(&t, t.option.expiry_unix_ms() * 1000, u64::MAX).is_err());
    u = t.clone();
    u.option = u.option.with_settlement(OptionSettlement::Quote);
    assert!(check_inverse_iv(&u, cut, AGE).is_err());
    Ok(())
}

#[test]
fn validate_contract_identity() -> Test {
    let s = SAMPLE.lines().next().ok_or("row")?;
    for bad in ["ETH_USDC", "8JUN20", "9876", "Q"] {
        let key = match bad {
            "ETH_USDC" => "BTC",
            "8JUN20" => "9JUN20",
            "9876" => "9875",
            _ => "-P",
        };
        assert!(parse(&s.replacen(key, bad, 1)).is_err());
    }
    assert!(parse("truncated").is_err());
    Ok(())
}

fn synthetic() -> Result<(u64, Vec<InverseTick>), Error> {
    let (cut, t) = btc()?;
    let ms = cut / 1000;
    let mut v = Vec::new();
    for days in [90_u64, 180] {
        for x in [0.85, 0.92, 1.0, 1.08, 1.15] {
            let k = if x < 1.0 { OptionType::Put } else { OptionType::Call };
            let o = EuropeanOption::new(format!("fixture-{days}-{x}"), 1, t.option.pair().clone(), k, 100.0 * x, ms + days * 86_400_000, 1.0)?
                .with_settlement(OptionSettlement::Base);
            let px = |vol| fq_core::math::black76(k, 1.0, x, vol, days as f64 / 365.0).map(|b| b.price);
            v.push(InverseTick {
                option: o,
                source_us: ms * 1000,
                received_us: Some(ms * 1000),
                forward: 100.0,
                coin: [px(0.49)?, px(0.50)?, px(0.51)?],
                iv_percent: [49.0, 50.0, 51.0],
            });
        }
    }
    Ok((ms * 1000, v))
}

#[test]
fn normalized_surface_and_risk_replay() -> Test {
    let (cut, mut ticks) = synthetic()?;
    let c = chains(cut, &ticks)?;
    ticks.reverse();
    assert_eq!(chains(cut, &ticks)?, c);
    for mode in [SurfaceWeights::PerExpiry, SurfaceWeights::Shared] {
        let f = fit(&c, mode)?;
        assert_eq!(f.surface().markets().spot().pair().quote().code(), "UNIT");
        assert_eq!(f.rows().len(), 2);
        let (id, slope) = probe(&f)?;
        assert!(id.starts_with("norm-") && slope.is_finite() && slope.abs() > 1e-6);
        assert_eq!(f, fit(&c, mode)?);
    }
    Ok(())
}

#[test]
fn no_cross_asset_or_stale_backfill() -> Test {
    let (cut, mut v) = synthetic()?;
    v[0].received_us = None;
    assert!(chains(cut, &v).is_err());
    v[0].received_us = Some(cut);
    v[0].source_us = cut - AGE - 1;
    assert!(chains(cut, &v).is_err());
    v[0].source_us = cut;
    v[0].forward = 100.2;
    assert!(chains(cut, &v).is_err());
    v[0].forward = 100.0;
    v.push(v[0].clone());
    assert!(chains(cut, &v).is_err());
    v.pop();
    v[0].option =
        EuropeanOption::new("eth", 1, AssetPair::new(Asset::new("ETH")?, Asset::new("USD")?)?, OptionType::Put, 85.0, v[0].option.expiry_unix_ms(), 1.0)?
            .with_settlement(OptionSettlement::Base);
    assert!(chains(cut, &v).is_err());
    Ok(())
}

#[test]
fn calendar_inversion_stays_rejected() -> Test {
    let (cut, mut v) = synthetic()?;
    for r in &mut v[5..] {
        let px = |vol| fq_core::math::black76(r.option.kind(), 1.0, r.option.strike() / 100.0, vol, 180.0 / 365.0).map(|b| b.price);
        r.coin = [px(0.24)?, px(0.25)?, px(0.26)?];
        r.iv_percent = [24.0, 25.0, 26.0];
    }
    assert!(matches!(fit(&chains(cut, &v)?, SurfaceWeights::PerExpiry), Err(SurfaceFitError::Calendar { .. })));
    Ok(())
}
