use SurfaceMove::*;
use SurfaceWeights::{PerExpiry, Shared};
use approx::assert_abs_diff_eq;
use fq_crypto::*;
#[path = "../fixtures/surface_scenario.rs"]
mod data;
use data::*;
type Test = Result<(), Box<dyn std::error::Error>>;

fn sample(mode: SurfaceWeights) -> Result<SurfaceScenario, Box<dyn std::error::Error>> {
    let c = chains()?;
    Ok(run_surface_scenario(&fit_option_surface(&inputs(&c), &GRID, mode)?, &book(&c)?, &moves(&c)?)?)
}

#[test]
fn joint_and_standalone_reference() -> Test {
    // Independent normal CDF, QR least squares and linear call interpolation.
    for (mode, joint, residual, deltas) in [
        (PerExpiry, -0.08414656533258, 0.00005076083176, [0.0, -0.06318832713801, -0.00150389760831, -0.01142109902700, -0.00808400239101]),
        (Shared, -0.08616978929423, 0.00003659167831, [0.0, -0.08099374075013, -0.00479206864729, -0.00118592694154, 0.00076535536642]),
    ] {
        let r = sample(mode)?;
        let a = r.attribution?;
        assert_abs_diff_eq!(r.quote_pnl.amount(), joint, epsilon = 1e-9);
        assert_abs_diff_eq!(a.interaction.amount(), residual, epsilon = 1e-9);
        assert_eq!(a.standalone.len(), 5);
        for (x, y) in a.standalone.iter().zip(deltas) {
            assert_abs_diff_eq!(x.amount(), y, epsilon = 1e-9);
        }
        let sum = a.standalone.iter().map(Money::amount).sum::<f64>();
        assert_abs_diff_eq!(sum + a.interaction.amount(), joint, epsilon = 1e-9);
    }
    Ok(())
}

#[test]
fn refit_preserves_evidence_and_strikes() -> Test {
    let r = sample(Shared)?;
    let c = r.shocked_fit.rows()[0].smile.chain();
    let cal = &c.calibration;
    let old = r.fit.rows()[0].smile.chain();
    assert_eq!(cal.window, old.calibration.window);
    assert_abs_diff_eq!(cal.markets.spot().price(), 84.0, epsilon = 1e-12);
    assert_abs_diff_eq!(cal.lines[0].reconstructed_forward, 125.125, epsilon = 1e-10);
    assert_eq!(cal.lines[1].observation, old.calibration.lines[1].observation);
    assert_abs_diff_eq!(cal.lines[1].quote_discount, 1.0 / 1.251, epsilon = 1e-12);
    assert_eq!(c.rows[3].option, old.rows[3].option);
    assert_eq!(c.rows[3].observation.times, old.rows[3].observation.times);
    assert_eq!(c.rows[2].observation, old.rows[2].observation);
    assert_eq!(r.shocked, value_option_book(r.shocked_fit.surface(), &r.positions)?);
    assert_eq!(r.shocked_fit.mode(), Shared);
    Ok(())
}

#[test]
fn native_change_plus_retranslation_matches_quote() -> Test {
    let r = sample(PerExpiry)?;
    assert_eq!(r.legs[0].settlement_pnl.currency().code(), "BTC");
    assert_eq!(r.legs[1].settlement_pnl.currency().code(), "USD");
    assert_abs_diff_eq!(r.legs[0].retranslation.amount(), -0.5828171279049652, epsilon = 1e-9);
    assert_abs_diff_eq!(r.legs[0].native_change_in_quote.amount(), 84.0 * r.legs[0].settlement_pnl.amount(), epsilon = 1e-12);
    assert_abs_diff_eq!(r.legs[1].retranslation.amount(), 0.0, epsilon = 1e-14);
    for l in &r.legs {
        assert_abs_diff_eq!(l.native_change_in_quote.amount() + l.retranslation.amount(), l.quote_pnl.amount(), epsilon = 1e-12);
    }
    assert_abs_diff_eq!(r.legs[0].quote_pnl.amount() + r.legs[1].quote_pnl.amount(), r.quote_pnl.amount(), epsilon = 1e-12);
    Ok(())
}

#[test]
fn spot_only_changes_base_units_with_fixed_usd_quotes() -> Test {
    let r = sample(PerExpiry)?;
    let run = |m| run_surface_scenario(&r.fit, &r.positions, &[m]);
    let a = run(SpotMultiplier(1.05))?;
    let b = run(SpotShift(usd(4.0)?))?;
    assert_eq!(a.shocked_fit, b.shocked_fit);
    assert!(a.quote_pnl.amount().abs() < 1e-9);
    assert!(a.legs[0].settlement_pnl.amount().abs() > 0.001);
    assert!(a.attribution?.interaction.amount().abs() < 1e-12);
    Ok(())
}

#[test]
fn btc_contract_premium_uses_shocked_spot() -> Test {
    let mut c = chains()?;
    let old = &c[0];
    let mut q: Vec<_> = old.rows.iter().map(|r| (r.option.clone(), r.observation.clone())).collect();
    let obs = &mut q[3].1;
    let coin = |x| Money::new(x * 0.25 / 80.0, Asset::new("BTC")?);
    obs.bid = coin(obs.bid.amount())?;
    obs.ask = coin(obs.ask.amount())?;
    obs.unit = PremiumUnit::PerContract;
    let bid = obs.bid.amount();
    c[0] = calibrate_option_chain(&old.calibration, &q, old.zero_bid, old.max_volatility)?;
    let f = fit_option_surface(&inputs(&c), &GRID, Shared)?;
    let r = run_surface_scenario(&f, &book(&c)?, &[premium("6m-125", 0.05)?, SpotShift(usd(0.4)?)])?;
    let row = &r.shocked_fit.rows()[0].smile.chain().rows[3];
    assert_abs_diff_eq!(row.observation.bid.amount(), bid + 0.05 * 0.25 / 80.4, epsilon = 1e-14);
    assert_abs_diff_eq!(row.bid.quote_per_contract, bid * 80.4 + 0.0125, epsilon = 1e-12);
    assert!(r.attribution.is_ok());
    Ok(())
}

#[test]
fn premium_only_matches_batch16() -> Test {
    let r = sample(Shared)?;
    let b = risk_option_premiums(&r.fit, &r.positions, &[bump("6m-125", 0.05)?])?;
    for (h, s) in [(0.05, &b.buckets[0].up), (-0.05, &b.buckets[0].down)] {
        let a = run_surface_scenario(&r.fit, &r.positions, &[premium("6m-125", h)?])?;
        assert_eq!(a.shocked, s.book);
        assert_eq!(a.quote_pnl, s.quote_pnl);
    }
    Ok(())
}

#[test]
fn replay_and_order_independence() -> Test {
    let r = sample(Shared)?;
    assert_eq!(r, run_surface_scenario(&r.fit, &r.positions, &r.moves)?);
    let mut m = r.moves.clone();
    m.reverse();
    let a = run_surface_scenario(&r.fit, &r.positions, &m)?;
    assert_eq!(a.shocked_fit, r.shocked_fit);
    let mut d = a.attribution?.standalone;
    d.reverse();
    assert_eq!(d, r.attribution?.standalone);
    Ok(())
}

#[test]
fn identity_preserves_explicit_wing() -> Test {
    let c = chains()?;
    let mut i = inputs(&c);
    i[0].left = WingPolicy::MixtureTo(85.0);
    let f = fit_option_surface(&i, &[0.7, 1.0, 1.2], PerExpiry)?;
    let r = run_surface_scenario(&f, &book(&c)?, &[SpotMultiplier(1.0)])?;
    assert_eq!(r.shocked_fit, f);
    assert_eq!(r.shocked, r.base);
    Ok(())
}

#[test]
fn valid_joint_can_have_invalid_isolation() -> Test {
    let r = sample(Shared)?;
    let m = [premium("6m-125", 0.4)?, premium("6m-117.5", 0.2)?, premium("6m-132.5", 0.2)?];
    assert!(run_surface_scenario(&r.fit, &r.positions, &m[..1]).is_err());
    let ok = run_surface_scenario(&r.fit, &r.positions, &m)?;
    assert!(matches!(ok.attribution, Err(IsolatedMoveError { index: 0, .. })));
    assert_eq!(ok.shocked, value_option_book(ok.shocked_fit.surface(), &r.positions)?);
    Ok(())
}

#[test]
fn isolated_success_does_not_waive_joint_checks() -> Test {
    let r = sample(PerExpiry)?;
    let m = [premium("6m-125", 0.30)?, premium("6m-117.5", -0.20)?];
    for x in &m {
        run_surface_scenario(&r.fit, &r.positions, std::slice::from_ref(x))?;
    }
    assert!(run_surface_scenario(&r.fit, &r.positions, &m).is_err());
    Ok(())
}

#[test]
fn reject_duplicate_targets() -> Test {
    let r = sample(PerExpiry)?;
    for m in &r.moves {
        assert!(run_surface_scenario(&r.fit, &r.positions, &[m.clone(), m.clone()]).is_err());
    }
    assert!(run_surface_scenario(&r.fit, &r.positions, &[SpotMultiplier(1.0), SpotShift(usd(1.0)?)]).is_err());
    Ok(())
}

#[test]
fn reject_stale_or_missing_keys() -> Test {
    let r = sample(PerExpiry)?;
    for m in [
        Forward { instrument_id: "6m".into(), specification_version: 2, multiplier: 1.01 },
        QuoteRate { maturity_unix_ms: 1, shift: 0.01 },
        Premium { instrument_id: "6m-125".into(), specification_version: 6, shift: usd(0.05)? },
        premium("missing", 0.01)?,
    ] {
        assert!(run_surface_scenario(&r.fit, &r.positions, &[m]).is_err());
    }
    Ok(())
}

#[test]
fn reject_currency_substitution() -> Test {
    let r = sample(Shared)?;
    for code in ["BTC", "USDC", "USDT", "EUR"] {
        let x = Money::new(0.05, Asset::new(code)?)?;
        for m in [SpotShift(x.clone()), Premium { instrument_id: "6m-125".into(), specification_version: 7, shift: x }] {
            assert!(run_surface_scenario(&r.fit, &r.positions, &[m]).is_err());
        }
    }
    Ok(())
}

#[test]
fn reject_bad_joint_inputs() -> Test {
    let r = sample(Shared)?;
    assert!(run_surface_scenario(&r.fit, &[], &r.moves).is_err());
    assert!(run_surface_scenario(&r.fit, &r.positions, &[]).is_err());
    for m in [
        SpotMultiplier(f64::NAN),
        SpotShift(usd(-80.0)?),
        SpotShift(usd(1e-24)?),
        premium("6m-90", -2.0)?,
        premium("6m-125", 1e-24)?,
        QuoteRate { maturity_unix_ms: r.base.legs[1].expiry_unix_ms, shift: -2.0 },
        Forward { instrument_id: "6m".into(), specification_version: 1, multiplier: 2.0 },
    ] {
        assert!(run_surface_scenario(&r.fit, &r.positions, &[m]).is_err());
    }
    Ok(())
}
