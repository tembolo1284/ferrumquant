use SurfaceWeights::{PerExpiry, Shared};
use fq_crypto::*;
#[path = "../fixtures/surface_fit.rs"]
mod data;
use data::*;
type Test = Result<(), Box<dyn std::error::Error>>;

fn alt() -> SmileBasis {
    SmileBasis { core_vol: 0.24, wide_vol: 0.68, shift: 0.10, ..basis() }
}

#[test]
fn recovers_known_basis_from_two_wrong_rows() -> Test {
    let c = chains()?;
    let mut i = inputs(&c);
    for x in &mut i {
        x.basis = alt();
    }
    let base = fit_option_surface(&i, &GRID, PerExpiry)?;
    let s = select_surface_basis(&base, &[&[basis()], &[basis()]])?;
    assert_eq!(s.winner, 3);
    assert_eq!(s.fit, fit_option_surface(&inputs(&c), &GRID, PerExpiry)?);
    assert!(matches!(s.trials[3].scaled_sse,Ok(x) if x<1e-15));
    assert_eq!(s.trials[1].bases, [basis(), alt()]);
    assert_eq!(s.trials[2].bases, [alt(), basis()]);
    assert_eq!(base, fit_option_surface(&i, &GRID, PerExpiry)?);
    Ok(())
}

#[test]
fn replay_every_candidate_in_both_modes() -> Test {
    let c = chains()?;
    for mode in [Shared, PerExpiry] {
        let base = fit_option_surface(&inputs(&c), &GRID, mode)?;
        let menu = [alt(), SmileBasis { core_vol: 0.7, wide_vol: 1.2, ..basis() }];
        let s = select_surface_basis(&base, &[&menu, &[alt()]])?;
        assert_eq!(s, select_surface_basis(&base, &[&menu, &[alt()]])?);
        assert_eq!(s.trials.len(), 6);
        let mut best = f64::INFINITY;
        let mut winner = 0;
        for (j, t) in s.trials.iter().enumerate() {
            let mut i = inputs(&c);
            for (x, b) in i.iter_mut().zip(&t.bases) {
                x.basis = *b;
            }
            match fit_option_surface(&i, &GRID, mode) {
                Err(e) => assert_eq!(t.scaled_sse, Err(e)),
                Ok(f) => {
                    let v: f64 = f.rows().iter().flat_map(|r| r.smile.residuals()).map(|r| r.scaled_error * r.scaled_error).sum();
                    assert_eq!(t.scaled_sse, Ok(v));
                    if v < best {
                        best = v;
                        winner = j;
                    }
                    if j == s.winner {
                        assert_eq!(f, s.fit);
                    }
                }
            }
        }
        assert_eq!(s.winner, winner);
        assert!(matches!(s.trials[2].scaled_sse, Err(SurfaceFitError::Calendar { .. })));
    }
    Ok(())
}

#[test]
fn shared_weights_are_refitted_jointly() -> Test {
    let c = chains()?;
    let mut i = inputs(&c);
    i[1].basis = SmileBasis { core_vol: 0.34, wide_vol: 0.80, ..basis() };
    let f = fit_option_surface(&i, &GRID, Shared)?;
    let s = select_surface_basis(&f, &[&[], &[basis()]])?;
    assert_eq!(s.winner, 1);
    let a = &s.fit.rows()[0].smile;
    let b = &s.fit.rows()[1].smile;
    assert_eq!(a.weights().map(f64::to_bits), b.weights().map(f64::to_bits));
    assert_ne!(a.weights().map(f64::to_bits), f.rows()[0].smile.weights().map(f64::to_bits));
    assert_eq!(a.basis(), basis());
    Ok(())
}

#[test]
fn empty_menus_and_exact_ties_keep_baseline() -> Test {
    let c = chains()?;
    let f = fit_option_surface(&inputs(&c), &GRID, Shared)?;
    for menu in [&[][..], &[basis(), basis()]] {
        let s = select_surface_basis(&f, &[menu, &[]])?;
        assert_eq!(s.winner, 0);
        assert_eq!(s.fit, f);
        assert_eq!(s.trials.len(), menu.len() + 1);
    }
    Ok(())
}

#[test]
fn reject_malformed_menus_and_floor_games() -> Test {
    let c = chains()?;
    let f = fit_option_surface(&inputs(&c), &GRID, PerExpiry)?;
    assert!(select_surface_basis(&f, &[&[]]).is_err());
    for b in [
        SmileBasis { floor: 1.0, ..basis() },
        SmileBasis { wide_vol: 0.2, ..basis() },
        SmileBasis { core_vol: f64::NAN, ..basis() },
        SmileBasis { shift: 1.0, ..basis() },
        SmileBasis { shift: 0.0, ..basis() },
        SmileBasis { wide_vol: f64::INFINITY, ..basis() },
    ] {
        assert!(select_surface_basis(&f, &[&[], &[b]]).is_err());
    }
    Ok(())
}

#[test]
fn reject_excessive_product_before_search() -> Test {
    let c = chains()?;
    let f = fit_option_surface(&inputs(&c), &GRID, Shared)?;
    assert!(select_surface_basis(&f, &[&[alt(); 63], &[alt(); 64]]).is_err());
    Ok(())
}

#[test]
fn wings_and_grid_survive_selection() -> Test {
    let c = chains()?;
    let mut i = inputs(&c);
    i[0].basis = alt();
    i[0].left = WingPolicy::MixtureTo(85.0);
    i[0].right = WingPolicy::MixtureTo(165.0);
    let grid = [0.7, 1.0, 1.3];
    let f = fit_option_surface(&i, &grid, PerExpiry)?;
    let s = select_surface_basis(&f, &[&[basis()], &[]])?;
    assert_eq!(s.winner, 1);
    assert_eq!(s.fit.surface().moneyness(), grid);
    for (r, x) in s.fit.rows().iter().zip(i) {
        assert_eq!((r.left, r.right), (x.left, x.right));
        assert_eq!(r.smile.chain(), x.chain);
    }
    Ok(())
}

#[test]
fn failed_iv_cap_is_evidence_not_a_wider_bracket() -> Test {
    let mut c = chains()?;
    for x in &mut c {
        let q: Vec<_> = x.rows.iter().map(|r| (r.option.clone(), r.observation.clone())).collect();
        *x = calibrate_option_chain(&x.calibration, &q, x.zero_bid, 0.55)?;
    }
    let f = fit_option_surface(&inputs(&c), &GRID, PerExpiry)?;
    let high = SmileBasis { core_vol: 0.65, wide_vol: 0.8, ..basis() };
    let s = select_surface_basis(&f, &[&[], &[high]])?;
    assert!(matches!(s.trials[1].scaled_sse, Err(SurfaceFitError::Option(_))));
    assert_eq!(s.fit, f);
    Ok(())
}

#[test]
fn premium_risk_uses_the_winning_basis() -> Test {
    let c = chains()?;
    let mut i = inputs(&c);
    i[0].basis = alt();
    let f = fit_option_surface(&i, &GRID, PerExpiry)?;
    let s = select_surface_basis(&f, &[&[basis()], &[]])?;
    let o = &c[0].rows[3].option;
    let b = PremiumBump { instrument_id: o.instrument_id().into(), specification_version: 7, quote_per_base: Money::new(1e-5, o.pair().quote().clone())? };
    let p = [SurfacePosition::new(o.clone().with_settlement(OptionSettlement::Base), 1.0)?];
    let risk = risk_option_premiums(&s.fit, &p, &[b])?;
    assert_eq!(risk.fit, fit_option_surface(&inputs(&c), &GRID, PerExpiry)?);
    assert_eq!(risk.base.legs[0].settlement_value.currency().code(), "BTC");
    assert_eq!(risk.base.quote_value.currency().code(), "USD");
    assert!(risk.buckets[0].quote_slope.is_finite());
    Ok(())
}
