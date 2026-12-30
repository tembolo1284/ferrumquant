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

#[path = "../fixtures/strike_holdout.rs"]
mod holdout;
use holdout::omit;

#[test]
fn withheld_fields_cannot_move_the_fit() -> Test {
    let (cut, mut v) = synthetic()?;
    v[0].forward = 99.98;
    v[1].forward = 99.99;
    v[4].forward = 100.01;
    v[2].forward = 99.97;
    let a = omit(cut, &v, 2)?;
    v[2].forward = 100.02;
    v[2].coin = v[2].coin.map(|x| x + 0.001);
    v[2].iv_percent = [60.0; 3];
    let b = omit(cut, &v, 2)?;
    assert_abs_diff_eq!(a.forward, 100.0);
    assert_eq!(a.training, b.training);
    assert_eq!(a.target.0, b.target.0);
    let menu = [SmileBasis { core_vol: 0.4, wide_vol: 0.7, shift: 0.08, floor: 0.0001 }];
    for mode in [SurfaceWeights::PerExpiry, SurfaceWeights::Shared] {
        let select = |f: &holdout::Fold| select_surface_basis(&fit(&f.training, mode)?, &[&menu, &menu]);
        let x = select(&a)?;
        let y = select(&b)?;
        assert_eq!(x, y);
        let p = score_unseen_strike(&x.fit, &a.target.0, &a.target.1)?;
        let q = score_unseen_strike(&y.fit, &b.target.0, &b.target.1)?;
        assert_eq!(p.prediction, q.prediction);
        assert_abs_diff_eq!(p.smooth.error - q.smooth.error, 0.001, epsilon = 1e-12);
    }
    Ok(())
}

#[test]
fn remove_both_rights_only_at_target_expiry() -> Test {
    let (cut, mut v) = synthetic()?;
    let mut t = v[2].clone();
    t.option = EuropeanOption::new("opposite", 1, t.option.pair().clone(), OptionType::Put, 100.0, t.option.expiry_unix_ms(), 1.0)?
        .with_settlement(OptionSettlement::Base);
    v.push(t);
    let a = omit(cut, &v, 2)?;
    assert_eq!(a.training, omit(cut, &v, 10)?.training);
    assert_eq!((a.training[0].rows.len(), a.training[1].rows.len()), (4, 5));
    Ok(())
}

#[test]
fn target_clock_checked_before_truncation() -> Test {
    let (cut, mut v) = synthetic()?;
    v[2].received_us = Some(cut + 1);
    assert!(omit(cut, &v, 2).is_err());
    v[2].received_us = Some(cut);
    v[2].source_us = cut - AGE - 1;
    assert!(omit(cut, &v, 2).is_err());
    v[2].source_us += 1;
    omit(cut, &v, 2)?;
    Ok(())
}

fn prior_pair() -> Result<(SurfaceFit, SurfaceFit), Error> {
    let (cut, mut v) = synthetic()?;
    let old = fit(&omit(cut, &v, 2)?.training, SurfaceWeights::PerExpiry)?;
    v[1].coin = v[1].coin.map(|x| x + 0.0001);
    let now = fit(&omit(cut + 5_000_000, &v, 2)?.training, SurfaceWeights::PerExpiry)?;
    Ok((old, now))
}

#[test]
fn prior_basis_uses_current_inputs() -> Test {
    let (old, now) = prior_pair()?;
    assert_eq!(refit_prior_basis(&now, &old)?, now);
    let menu = [SmileBasis { core_vol: 0.4, wide_vol: 0.7, shift: 0.08, floor: 0.0001 }];
    let chosen = select_surface_basis(&old, &[&menu, &menu])?;
    assert_ne!(chosen.winner, 0);
    let got = refit_prior_basis(&now, &chosen.fit)?;
    let inputs: Vec<_> = now.rows().iter().zip(&chosen.trials[chosen.winner].bases).map(|(r, b)| SurfaceInput::new(r.smile.chain(), *b)).collect();
    assert_eq!(got, fit_option_surface(&inputs, now.surface().moneyness(), now.mode())?);
    assert_ne!(got.rows()[0].smile.weights().map(f64::to_bits), chosen.fit.rows()[0].smile.weights().map(f64::to_bits));
    Ok(())
}

#[test]
fn prior_basis_requires_strict_time_order() -> Test {
    let (old, now) = prior_pair()?;
    assert!(refit_prior_basis(&old, &old).is_err());
    assert!(refit_prior_basis(&old, &now).is_err());
    Ok(())
}

#[test]
fn prior_basis_rejects_mode_or_floor_change() -> Test {
    let (old, now) = prior_pair()?;
    let mut i: Vec<_> = now.rows().iter().map(|r| SurfaceInput::new(r.smile.chain(), r.smile.basis())).collect();
    let grid = now.surface().moneyness();
    let shared = fit_option_surface(&i, grid, SurfaceWeights::Shared)?;
    assert!(refit_prior_basis(&shared, &old).is_err());
    i[0].basis.floor *= 2.0;
    assert!(refit_prior_basis(&fit_option_surface(&i, grid, now.mode())?, &old).is_err());
    Ok(())
}

#[test]
fn prior_basis_checks_currency_and_expiry() -> Test {
    let (cut, v) = synthetic()?;
    let base = fit(&chains(cut, &v)?, SurfaceWeights::Shared)?;
    for shift in [0, 86_400_000] {
        let mut sample = v.clone();
        for t in &mut sample {
            let o = &t.option;
            let asset = if shift == 0 { "ETH" } else { "BTC" };
            let pair = AssetPair::new(Asset::new(asset)?, Asset::new("USD")?)?;
            t.option =
                EuropeanOption::new(o.instrument_id(), 1, pair, o.kind(), o.strike(), o.expiry_unix_ms() + shift, 1.0)?.with_settlement(OptionSettlement::Base);
        }
        let now = fit(&chains(cut + 1000, &sample)?, base.mode())?;
        assert!(refit_prior_basis(&now, &base).is_err());
    }
    Ok(())
}
