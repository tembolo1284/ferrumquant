use RelativeClass::*;
use approx::assert_abs_diff_eq;
use fq_crypto::*;
#[path = "../fixtures/surface_scenario.rs"]
pub mod data;
use data::*;
type Test = Result<(), Box<dyn std::error::Error>>;
const EMPTY: [&[SmileBasis]; 2] = [&[], &[]];

fn omit(j: usize) -> Result<([OptionChain; 2], ChainRow), OptionError> {
    let mut c = chains()?;
    let t = c[0].rows.remove(j);
    let r = &c[0];
    let q: Vec<_> = r.rows.iter().map(|a| (a.option.clone(), a.observation.clone())).collect();
    c[0] = calibrate_option_chain(&r.calibration, &q, r.zero_bid, r.max_volatility)?;
    Ok((c, t))
}
fn rv(c: &[OptionChain; 2], r: &ChainRow, b: &PremiumBump) -> Result<RelativeValue, RelativeError> {
    strike_relative_value(&inputs(c), &GRID, &EMPTY, &r.option, &r.observation, b)
}

#[test]
fn compare_with_direct_call_and_put_holdouts() -> Test {
    for j in [2, 3] {
        let (c, t) = omit(j)?;
        let v = rv(&c, &t, &bump("6m-105", 0.01)?)?;
        for (mode, a) in [(SurfaceWeights::PerExpiry, &v.per_expiry), (SurfaceWeights::Shared, &v.shared)] {
            let f = fit_option_surface(&inputs(&c), &GRID, mode)?;
            let s = score_unseen_strike(&f, &t.option, &t.observation)?;
            assert_eq!(a.base.score, s);
            assert_eq!(a.up.fixed, a.up.reselected);
            assert_eq!(a.down.fixed, a.down.reselected);
        }
        assert!(v.per_expiry.base.iv_error.abs() < 1e-8);
        assert_abs_diff_eq!(v.absolute_iv_gap, (v.shared.base.iv_error - v.per_expiry.base.iv_error).abs(), epsilon = 1e-12);
    }
    Ok(())
}

#[test]
fn rich_and_cheap_keep_training_prices_unchanged() -> Test {
    let (c, mut t) = omit(3)?;
    let h = bump("6m-105", 0.01)?;
    let mut i = inputs(&c);
    let m = [i[0].basis];
    i[0].basis.core_vol = 0.24;
    let price = |q: &OptionQuote| strike_relative_value(&i, &GRID, &[&m, &[]], &t.option, q, &h);
    let a = price(&t.observation)?;
    assert_eq!(a.per_expiry.winner, 1);
    for (p, kind) in [(7.0, Cheap), (17.0, Rich)] {
        t.observation.bid = usd(p)?;
        t.observation.ask = usd(p + 0.1)?;
        let v = price(&t.observation)?;
        assert_eq!(a.per_expiry.winner, v.per_expiry.winner);
        assert_eq!(a.shared.up.winner, v.shared.up.winner);
        assert_eq!(a.shared.down.reselected.score.prediction, v.shared.down.reselected.score.prediction);
        assert_abs_diff_eq!(a.stressed.low, v.stressed.low);
        assert_abs_diff_eq!(a.stressed.high, v.stressed.high);
        assert_eq!(v.stressed.class, kind);
        assert_eq!(v.stressed.edge > 0.0, kind == Cheap);
        assert_eq!(v.per_expiry.base.iv_error > 0.0, kind == Cheap);
        assert!(v.stressed.edge.abs() <= v.initial.edge.abs());
    }
    Ok(())
}

#[test]
fn boundaries_are_inside_and_locked_quotes_use_floor() -> Test {
    let (c, mut t) = omit(3)?;
    let h = bump("6m-105", 0.01)?;
    let a = rv(&c, &t, &h)?;
    t.observation.bid = usd(a.stressed.low)?;
    t.observation.ask = usd(a.stressed.high)?;
    let b = rv(&c, &t, &h)?;
    assert_eq!(b.stressed.class, Inside);
    t.observation.ask = t.observation.bid.clone();
    let v = rv(&c, &t, &h)?;
    assert_eq!(v.stressed.class, Mixed);
    assert_abs_diff_eq!(v.stressed.edge, 0.0);
    let s = v.per_expiry.base.score.smooth;
    assert_abs_diff_eq!(s.scaled_error, s.error / 0.01, epsilon = 1e-9);
    Ok(())
}

#[test]
fn exact_smile_stress_matches_batch17() -> Test {
    let (c, t) = omit(2)?;
    let f = fit_option_surface(&inputs(&c), &GRID, SurfaceWeights::Shared)?;
    let v = rv(&c, &t, &bump("6m-125", 0.02)?)?;
    let p = SurfacePosition::new(t.option.clone(), 1.0)?;
    for (x, s) in [(-0.02, v.shared.down), (0.02, v.shared.up)] {
        let d = run_surface_scenario(&f, std::slice::from_ref(&p), &[premium("6m-125", x)?])?;
        assert_eq!(s.fixed.score, score_unseen_strike(&d.shocked_fit, &t.option, &t.observation)?);
    }
    Ok(())
}

#[test]
fn coin_per_contract_preserves_price_and_native_pv() -> Test {
    let (c, mut t) = omit(2)?;
    let b = bump("6m-125", 0.01)?;
    let a = rv(&c, &t, &b)?;
    t.option = t.option.with_settlement(OptionSettlement::Base);
    let coin = |x: &Money| Money::new(x.amount() * 0.25 / 80.0, t.option.pair().base().clone());
    t.observation.bid = coin(&t.observation.bid)?;
    t.observation.ask = coin(&t.observation.ask)?;
    t.observation.unit = PremiumUnit::PerContract;
    let v = rv(&c, &t, &b)?;
    let s = v.per_expiry.base.score;
    assert_abs_diff_eq!(s.smooth.mid, a.per_expiry.base.score.smooth.mid, epsilon = 1e-12);
    assert_eq!(s.prediction.settlement_value.currency().code(), "BTC");
    assert_abs_diff_eq!(s.prediction.settlement_value.amount() * 80.0, s.smooth.fitted * 0.25, epsilon = 1e-12);
    Ok(())
}

#[test]
fn training_strike_or_edge_is_rejected() -> Test {
    let (c, t) = omit(0)?;
    let b = bump("6m-105", 0.01)?;
    for r in [&t, &c[0].rows[2]] {
        assert!(matches!(rv(&c, r, &b), Err(RelativeError::Base { .. })));
    }
    Ok(())
}

#[test]
fn reject_wrong_step_units_or_sign() -> Test {
    let (c, t) = omit(3)?;
    for (x, code) in [(0.0, "USD"), (-0.01, "USD"), (0.01, "BTC"), (0.01, "USDC"), (0.01, "USDT"), (0.01, "EUR")] {
        let mut b = bump("6m-105", 0.01)?;
        b.quote_per_base = Money::new(x, Asset::new(code)?)?;
        assert_eq!(rv(&c, &t, &b), Err(RelativeError::Step));
    }
    Ok(())
}

#[test]
fn holdout_cannot_be_its_own_shock() -> Test {
    let (c, t) = omit(3)?;
    let mut b = bump("6m-105", 0.01)?;
    b.specification_version += 1;
    for h in [b, bump("6m-125", 0.01)?, bump("6m-105", 100.0)?] {
        assert!(matches!(rv(&c, &t, &h), Err(RelativeError::Shock { direction: PremiumDirection::Down, .. })));
    }
    Ok(())
}

#[test]
fn same_target_cross_expiry_response_depends_on_pooling() -> Test {
    let (c, t) = omit(3)?;
    let v = rv(&c, &t, &bump("ref-100", 0.01)?)?;
    assert_eq!(v.per_expiry.base, v.per_expiry.up.fixed);
    assert_ne!(v.shared.base.score.prediction, v.shared.up.fixed.score.prediction);
    Ok(())
}

#[test]
fn a_training_bump_can_remove_a_discount_and_restore_the_seed() -> Test {
    let (c, mut t) = omit(2)?;
    let mut i = inputs(&c);
    let m = [i[0].basis];
    i[0].basis.core_vol += 0.005;
    t.observation.bid = usd(8.11)?;
    t.observation.ask = usd(8.12)?;
    let v = strike_relative_value(&i, &GRID, &[&m, &[]], &t.option, &t.observation, &bump("6m-125", 0.05)?)?;
    let a = v.per_expiry;
    assert_eq!((a.winner, a.down.winner, a.up.winner), (1, 1, 0));
    assert_abs_diff_eq!(a.up.reselected.score.smooth.fitted, 8.15133140469719, epsilon = 1e-8);
    assert_eq!(v.initial.class, Cheap);
    assert_eq!(v.stressed.class, Mixed);
    assert!(v.initial.edge > 0.01);
    assert_abs_diff_eq!(v.stressed.edge, 0.0);
    Ok(())
}

#[test]
fn no_common_edge_when_models_straddle_the_spread() -> Test {
    let (c, mut t) = omit(2)?;
    let b = bump("6m-125", 0.01)?;
    let x = rv(&c, &t, &b)?.initial;
    assert!(x.high - x.low > 1e-5);
    let mid = x.low.midpoint(x.high);
    t.observation.bid = usd(mid)?;
    t.observation.ask = usd(mid)?;
    let v = rv(&c, &t, &b)?;
    assert!(v.per_expiry.base.edge * v.shared.base.edge < 0.0);
    assert_eq!(v.initial.class, Mixed);
    assert_abs_diff_eq!(v.initial.edge, 0.0);
    Ok(())
}
