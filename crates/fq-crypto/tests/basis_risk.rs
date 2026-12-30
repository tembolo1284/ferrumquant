use SurfaceWeights::{PerExpiry, Shared};
use approx::assert_abs_diff_eq;
use fq_crypto::*;
#[path = "../fixtures/surface_scenario.rs"]
pub mod data;
use data::*;
type Test = Result<(), Box<dyn std::error::Error>>;
const ATM: &str = "6m-125";
const EMPTY: [&[SmileBasis]; 2] = [&[], &[]];

#[test]
fn fixed_matches_independent_and_pooled_projections() -> Test {
    let c = chains()?;
    let p = book(&c)?;
    for (mode, slope) in [(PerExpiry, -0.2284219805400804), (Shared, -0.023718538830827696)] {
        let f = fit_option_surface(&inputs(&c), &GRID, mode)?;
        let h = bump(ATM, 0.05)?;
        let old = risk_option_premiums(&f, &p, std::slice::from_ref(&h))?;
        let b = BasisRisk::new(&f, &EMPTY)?.premium(&p, &h)?;
        assert_eq!(b.down.fixed.shocked, old.buckets[0].down.book);
        assert_eq!(b.up.fixed.shocked, old.buckets[0].up.book);
        assert_abs_diff_eq!(b.fixed.slope, slope, epsilon = 1e-8);
        assert_eq!(b.fixed, b.reselected);
        assert_eq!(b.down.frozen.book, old.base);
        assert_eq!(b.up.frozen.book, old.base);
    }
    Ok(())
}

#[test]
fn up_can_switch_back_to_original_seed() -> Test {
    let c = chains()?;
    let p = book(&c)?;
    let mut i = inputs(&c);
    let m = [i[0].basis];
    i[0].basis.core_vol += 0.005;
    let seed = fit_option_surface(&i, &GRID, PerExpiry)?;
    let menu: [&[SmileBasis]; 2] = [&m, &[]];
    let r = BasisRisk::new(&seed, &menu)?;
    let b = r.premium(&p, &bump(ATM, 0.05)?)?;
    assert_eq!((r.base().winner, b.down.search.winner, b.up.search.winner), (1, 1, 0));
    assert_eq!(b.up.switched_expiries, [c[0].market.carry().expiry_unix_ms()]);
    assert!(b.down.switched_expiries.is_empty());
    let direct = run_surface_scenario(&seed, &p, &[premium(ATM, 0.05)?])?;
    assert_eq!(b.up.search, select_surface_basis(&direct.shocked_fit, &menu)?);
    assert_eq!(b.up.reselected.book, direct.shocked);
    assert_eq!(b.up.fixed.base, value_option_book(r.base().fit.surface(), &p)?);
    let d = b.reselected;
    assert_abs_diff_eq!(d.left, b.fixed.left);
    assert!((d.right - b.fixed.right).abs() > 0.09);
    assert_abs_diff_eq!(d.slope, -0.277832513017, epsilon = 1e-8);
    assert_abs_diff_eq!(d.curvature, (d.right - d.left) / 0.05, epsilon = 1e-12);
    let half = r.premium(&p, &bump(ATM, 0.025)?)?;
    assert_eq!(half.fixed, half.reselected);
    Ok(())
}

#[test]
fn joint_freezes_each_vol_and_retranslates_coin() -> Test {
    let c = chains()?;
    let f = fit_option_surface(&inputs(&c), &GRID, Shared)?;
    let (p, m) = (book(&c)?, moves(&c)?);
    let s = BasisRisk::new(&f, &EMPTY)?.compare(&p, &m)?;
    assert_eq!(s.fixed, run_surface_scenario(&f, &p, &m)?);
    let markets = s.fixed.shocked_fit.surface().markets();
    for (j, pos) in p.iter().enumerate() {
        let o = pos.option();
        let v = markets.market(o.expiry_unix_ms())?.value(o, s.fixed.base.legs[j].volatility, pos.signed_contracts())?;
        assert_eq!(s.frozen.book.legs[j], v);
    }
    assert_ne!(s.frozen.quote_pnl, s.fixed.quote_pnl);
    for v in [&s.frozen, &s.reselected] {
        let (a, b) = (&v.legs[0], &v.legs[1]);
        assert_eq!(a.settlement_pnl.currency().code(), "BTC");
        assert_eq!(b.settlement_pnl.currency().code(), "USD");
        assert_abs_diff_eq!(a.retranslation.amount(), 4.0 * s.fixed.base.legs[0].settlement_value.amount(), epsilon = 1e-12);
        assert_abs_diff_eq!(84.0 * a.settlement_pnl.amount() + a.retranslation.amount() + b.settlement_pnl.amount(), v.quote_pnl.amount(), epsilon = 1e-12);
    }
    Ok(())
}

#[test]
fn calendar_failures_remain_in_the_search_record() -> Test {
    let c = chains()?;
    let i = inputs(&c);
    let f = fit_option_surface(&i, &GRID, PerExpiry)?;
    let bad = SmileBasis { core_vol: 0.7, wide_vol: 1.2, ..i[0].basis };
    let b = BasisRisk::new(&f, &[&[bad], &[]])?.premium(&book(&c)?, &bump(ATM, 0.05)?)?;
    for d in [b.down, b.up] {
        assert_eq!(d.search.winner, 0);
        assert!(matches!(d.search.trials[1].scaled_sse, Err(SurfaceFitError::Calendar { .. })));
    }
    Ok(())
}

#[test]
fn ties_keep_first_slot_on_both_sides() -> Test {
    let c = chains()?;
    let i = inputs(&c);
    let f = fit_option_surface(&i, &GRID, Shared)?;
    let b = BasisRisk::new(&f, &[&[i[0].basis], &[i[1].basis]])?.premium(&book(&c)?, &bump("ref-100", 0.02)?)?;
    for d in [b.down, b.up] {
        assert_eq!(d.search.trials.len(), 4);
        assert_eq!(d.search.winner, 0);
        assert!(d.switched_expiries.is_empty());
    }
    Ok(())
}

#[test]
fn signed_positions_scale_both_differences() -> Test {
    let c = chains()?;
    let f = fit_option_surface(&inputs(&c), &GRID, Shared)?;
    let r = BasisRisk::new(&f, &EMPTY)?;
    let price = |n| -> Result<_, Box<dyn std::error::Error>> { Ok(r.premium(&[SurfacePosition::new(c[1].rows[3].option.clone(), n)?], &bump(ATM, 0.05)?)?) };
    let (a, b) = (price(1.0)?, price(-2.0)?);
    assert_abs_diff_eq!(a.fixed.slope * -2.0, b.fixed.slope, epsilon = 1e-10);
    assert_abs_diff_eq!(a.reselected.right * -2.0, b.reselected.right, epsilon = 1e-10);
    Ok(())
}

#[test]
fn rejects_mismatched_menus() -> Test {
    let c = chains()?;
    let i = inputs(&c);
    let f = fit_option_surface(&i, &GRID, Shared)?;
    let mut wrong = i[0].basis;
    wrong.floor *= 2.0;
    assert!(BasisRisk::new(&f, &[&[]]).is_err());
    assert!(BasisRisk::new(&f, &[&[wrong], &[]]).is_err());
    Ok(())
}

#[test]
fn positive_step_in_exact_quote_currency_only() -> Test {
    let c = chains()?;
    let f = fit_option_surface(&inputs(&c), &GRID, Shared)?;
    let r = BasisRisk::new(&f, &EMPTY)?;
    for (x, ccy) in [(0.0, "USD"), (-0.1, "USD"), (0.1, "BTC"), (0.1, "USDC"), (0.1, "USDT"), (0.1, "EUR")] {
        let mut b = bump(ATM, 0.1)?;
        b.quote_per_base = Money::new(x, Asset::new(ccy)?)?;
        assert!(matches!(r.premium(&book(&c)?, &b), Err(PremiumRiskError::Input(_))));
    }
    Ok(())
}

#[test]
fn no_partial_buckets_or_silent_rounding() -> Test {
    let c = chains()?;
    let f = fit_option_surface(&inputs(&c), &GRID, PerExpiry)?;
    let r = BasisRisk::new(&f, &EMPTY)?;
    for h in [100.0, 1e-18] {
        assert!(matches!(r.premium(&book(&c)?, &bump(ATM, h)?), Err(PremiumRiskError::Shock { direction: PremiumDirection::Down, .. })));
    }
    assert!(matches!(r.premium(&book(&c)?, &bump(ATM, 0.4)?), Err(PremiumRiskError::Shock { direction: PremiumDirection::Up, .. })));
    let mut b = bump(ATM, 0.05)?;
    b.specification_version += 1;
    assert!(r.premium(&book(&c)?, &b).is_err());
    Ok(())
}

#[test]
fn scenario_needs_positions_and_unique_moves() -> Test {
    let c = chains()?;
    let f = fit_option_surface(&inputs(&c), &GRID, Shared)?;
    let r = BasisRisk::new(&f, &EMPTY)?;
    let p = book(&c)?;
    let m = premium(ATM, 0.05)?;
    assert!(r.compare(&p, &[]).is_err());
    assert!(r.compare(&[], std::slice::from_ref(&m)).is_err());
    assert!(r.compare(&p, &[m.clone(), m]).is_err());
    Ok(())
}
