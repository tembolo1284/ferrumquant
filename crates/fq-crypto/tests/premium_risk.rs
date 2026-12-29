use SurfaceWeights::{PerExpiry, Shared};
use approx::assert_abs_diff_eq;
use fq_crypto::*;
#[path = "../fixtures/premium_risk.rs"]
mod data;
use data::*;
type Test = Result<(), Box<dyn std::error::Error>>;
const ATM: &str = "6m-125";

fn sample(mode: SurfaceWeights) -> Result<PremiumRisk, Box<dyn std::error::Error>> {
    let c = chains()?;
    Ok(risk_option_premiums(&fit_option_surface(&inputs(&c), &GRID, mode)?, &book(&c)?, &[bump(ATM, 0.05)?])?)
}

#[test]
fn independent_fit_is_local() -> Test {
    let r = sample(PerExpiry)?;
    let b = &r.buckets[0];
    // Independent normal-CDF design matrix and QR projection of the ATM shock.
    assert_abs_diff_eq!(b.quote_slope, -0.2284219805400804, epsilon = 1e-8);
    assert!(b.quote_curvature.abs() < 1e-7);
    for s in [&b.down, &b.up] {
        assert_eq!(s.book.legs[1], r.base.legs[1]);
        assert!(s.fits[0].scaled_rms > 0.0);
        assert_eq!(s.fits[0].spread_misses, 0);
    }
    Ok(())
}

#[test]
fn intermediate_expiry_inherits_half_the_normalized_move() -> Test {
    let c = chains()?;
    let f = fit_option_surface(&inputs(&c), &GRID, PerExpiry)?;
    let o = &c[0].rows[3].option;
    let t = (o.expiry_unix_ms() + c[1].rows[3].option.expiry_unix_ms()) / 2;
    let k = 12500_f64.sqrt();
    let p = EuropeanOption::new("9m", 1, o.pair().clone(), OptionType::Call, k, t, 1.0)?;
    let r = risk_option_premiums(&f, &[SurfacePosition::new(p, 1.0)?], &[bump(ATM, 0.05)?])?;
    let expected = 0.5 * 0.2284219805400804 * k * 0.8_f64.powf(0.25) / 125.0;
    assert_abs_diff_eq!(r.buckets[0].quote_slope, expected, epsilon = 1e-8);
    Ok(())
}

#[test]
fn pooled_fit_moves_both_expiries() -> Test {
    let r = sample(Shared)?;
    let b = &r.buckets[0];
    assert_abs_diff_eq!(b.quote_slope, -0.023718538830827696, epsilon = 1e-8);
    assert_abs_diff_eq!(b.up.leg_quote_pnl[1].amount() / 0.05, 0.10579959469088443, epsilon = 1e-8);
    assert_eq!(b.up.fits[0].weights.map(f64::to_bits), b.up.fits[1].weights.map(f64::to_bits));
    assert!(b.up.fits.iter().any(|f| f.spread_misses > 0));
    Ok(())
}

#[test]
fn native_and_quote_changes_reconcile_at_fixed_spot() -> Test {
    let r = sample(Shared)?;
    let b = &r.buckets[0];
    for s in [&b.down, &b.up] {
        let n = &s.leg_settlement_pnl;
        assert_eq!(n[0].currency().code(), "BTC");
        assert_eq!(n[1].currency().code(), "USD");
        assert_abs_diff_eq!(80.0 * n[0].amount(), s.leg_quote_pnl[0].amount(), epsilon = 1e-12);
        assert_abs_diff_eq!(80.0 * n[0].amount() + n[1].amount(), s.quote_pnl.amount(), epsilon = 1e-12);
    }
    Ok(())
}

fn rebuild(c: &OptionChain, q: OptionQuote) -> Result<OptionChain, OptionError> {
    let mut quotes: Vec<_> = c.rows.iter().map(|r| (r.option.clone(), r.observation.clone())).collect();
    quotes[3].1 = q;
    calibrate_option_chain(&c.calibration, &quotes, c.zero_bid, c.max_volatility)
}

#[test]
fn direct_rebuild_keeps_wings_grid_and_evidence() -> Test {
    let c = chains()?;
    let mut i = inputs(&c);
    i[0].left = WingPolicy::MixtureTo(85.0);
    let grid = [0.7, 1.0, 1.2];
    let f = fit_option_surface(&i, &grid, Shared)?;
    let mut p = book(&c)?;
    p[0] = SurfacePosition::new(c[0].rows[0].option.clone(), 2.0)?;
    let r = risk_option_premiums(&f, &p, &[bump(ATM, 0.05)?])?;
    assert_eq!(r.base, value_option_book(f.surface(), &p)?);
    for (h, s) in [(-0.05, &r.buckets[0].down), (0.05, &r.buckets[0].up)] {
        let mut q = c[0].rows[3].observation.clone();
        q.bid = Money::new(q.bid.amount() + h, Asset::new("USD")?)?;
        q.ask = Money::new(q.ask.amount() + h, Asset::new("USD")?)?;
        assert_eq!(q, s.observation);
        let changed = rebuild(&c[0], q)?;
        let mut j = i;
        j[0].chain = &changed;
        let direct = fit_option_surface(&j, &grid, Shared)?;
        assert_eq!(s.book, value_option_book(direct.surface(), &p)?);
        assert_eq!(s.fits[0].weights.map(f64::to_bits), direct.rows()[0].smile.weights().map(f64::to_bits));
    }
    Ok(())
}

#[test]
fn all_four_feed_conventions_agree() -> Test {
    let mut c = chains()?;
    let raw = c[0].rows[3].observation.clone();
    for (unit, m) in [(PremiumUnit::PerBaseUnit, 1.0), (PremiumUnit::PerContract, 0.25)] {
        for (asset, fx) in [("USD", 1.0), ("BTC", 80.0)] {
            let price = |x| Money::new(x * m / fx, Asset::new(asset)?);
            let q = OptionQuote { unit, bid: price(raw.bid.amount())?, ask: price(raw.ask.amount())?, ..raw.clone() };
            c[0] = rebuild(&c[0], q.clone())?;
            let r = risk_option_premiums(&fit_option_surface(&inputs(&c), &GRID, PerExpiry)?, &book(&c)?, &[bump(ATM, 0.05)?])?;
            let b = &r.buckets[0];
            assert_abs_diff_eq!(b.quote_slope, -0.2284219805400804, epsilon = 1e-8);
            assert_abs_diff_eq!(b.up.observation.ask.amount() - q.ask.amount(), 0.05 * m / fx, epsilon = 1e-13);
        }
    }
    Ok(())
}

#[test]
fn independent_buckets_replay_in_request_order() -> Test {
    let r = sample(Shared)?;
    let bumps = [bump("ref-100", 0.02)?, bump(ATM, 0.05)?];
    let both = risk_option_premiums(&r.fit, &r.positions, &bumps)?;
    assert_eq!(both.buckets[0].bump, bumps[0]);
    assert_eq!(both.buckets[1], r.buckets[0]);
    assert_eq!(both.fit, r.fit);
    assert_eq!(r, risk_option_premiums(&r.fit, &r.positions, &bumps[1..])?);
    Ok(())
}

#[test]
fn signed_positions_scale() -> Test {
    let r = sample(Shared)?;
    let p = r.positions.iter().map(|x| SurfacePosition::new(x.option().clone(), -2.0 * x.signed_contracts())).collect::<Result<Vec<_>, _>>()?;
    let s = risk_option_premiums(&r.fit, &p, &[bump(ATM, 0.05)?])?;
    assert_abs_diff_eq!(s.buckets[0].quote_slope, -2.0 * r.buckets[0].quote_slope, epsilon = 1e-10);
    Ok(())
}

#[test]
fn binding_weight_produces_finite_bump_curvature() -> Test {
    let c = chains()?;
    let mut i = inputs(&c);
    i[0].basis.core_vol = 0.27;
    let r = risk_option_premiums(&fit_option_surface(&i, &GRID, PerExpiry)?, &book(&c)?, &[bump("6m-90", 0.3)?])?;
    let b = &r.buckets[0];
    assert_abs_diff_eq!(b.down.fits[0].weights[1], 0.0, epsilon = 1e-14);
    assert!(b.up.fits[0].weights[1] > 0.05);
    assert_abs_diff_eq!(b.quote_curvature, -0.06938907693479, epsilon = 1e-7);
    Ok(())
}

#[test]
fn identity_version_and_duplicates_are_checked() -> Test {
    let r = sample(Shared)?;
    let b = bump(ATM, 0.05)?;
    for v in [vec![bump("stale", 0.05)?], vec![PremiumBump { specification_version: 8, ..b.clone() }], vec![b.clone(), b]] {
        assert!(risk_option_premiums(&r.fit, &r.positions, &v).is_err());
    }
    Ok(())
}

#[test]
fn amounts_and_denominations_are_checked() -> Test {
    let r = sample(PerExpiry)?;
    for asset in ["BTC", "USDC", "USDT", "EUR"] {
        let b = PremiumBump { quote_per_base: Money::new(0.05, Asset::new(asset)?)?, ..bump(ATM, 0.05)? };
        assert!(risk_option_premiums(&r.fit, &r.positions, &[b]).is_err());
    }
    for x in [0.0, -0.01, 1e-25] {
        assert!(risk_option_premiums(&r.fit, &r.positions, &[bump(ATM, x)?]).is_err());
    }
    assert!(bump(ATM, f64::NAN).is_err());
    Ok(())
}

#[test]
fn empty_and_unpriceable_requests_fail() -> Test {
    let r = sample(Shared)?;
    let bumps = [bump(ATM, 0.05)?];
    assert!(risk_option_premiums(&r.fit, &[], &bumps).is_err());
    assert!(risk_option_premiums(&r.fit, &r.positions, &[]).is_err());
    let outside = SurfacePosition::new(chains()?[0].rows[0].option.clone(), 1.0)?;
    assert!(risk_option_premiums(&r.fit, &[outside], &bumps).is_err());
    Ok(())
}

#[test]
fn failed_directions_are_identified_without_partial_results() -> Test {
    let r = sample(PerExpiry)?;
    for (id, h, expected) in [("6m-90", 2.0, PremiumDirection::Down), (ATM, 0.4, PremiumDirection::Up)] {
        let result = risk_option_premiums(&r.fit, &r.positions, &[bump("ref-100", 0.01)?, bump(id, h)?]);
        assert!(matches!(result,Err(PremiumRiskError::Shock{instrument_id,direction,..}) if instrument_id==id && direction==expected));
    }
    Ok(())
}
