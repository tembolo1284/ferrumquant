use SurfaceWeights::{PerExpiry, Shared};
use approx::assert_abs_diff_eq;
use fq_crypto::*;
#[path = "../fixtures/surface_fit.rs"]
mod data;
use data::{GRID, basis, chains, inputs};
type Test = Result<(), Box<dyn std::error::Error>>;

fn expiry(c: &OptionChain) -> u64 {
    c.market.carry().expiry_unix_ms()
}

#[test]
fn replay_recovers_each_fit() -> Test {
    let c = chains()?;
    let f = fit_option_surface(&inputs(&c), &GRID, PerExpiry)?;
    assert_eq!(f.mode(), PerExpiry);
    assert_eq!(f, fit_option_surface(&inputs(&c), &GRID, PerExpiry)?);
    for (row, chain) in f.rows().iter().zip(&c) {
        assert_eq!(row.smile, fit_smooth_smile(chain, basis())?);
        assert!(row.smile.scaled_rms() < 1e-9);
        for node in &row.nodes {
            assert_eq!(node.region, StrikeRegion::InRange);
            let p = f.surface().call_price(expiry(chain), node.strike)?;
            assert_abs_diff_eq!(p.amount(), row.smile.call_price(node.strike)?.amount(), epsilon = 1e-9);
        }
    }
    Ok(())
}

#[test]
fn lower_cash_price_is_not_a_calendar_crossing() -> Test {
    let c = chains()?;
    let f = fit_option_surface(&inputs(&c), &GRID, PerExpiry)?;
    let a = f.rows()[0].nodes[1];
    let b = f.rows()[1].nodes[1];
    assert_abs_diff_eq!(a.strike, 125.0, epsilon = 1e-12);
    assert_abs_diff_eq!(b.strike, 100.0, epsilon = 1e-12);
    assert_abs_diff_eq!(a.normalized_call, 0.10425749731573532, epsilon = 1e-10);
    assert_abs_diff_eq!(b.normalized_call, 0.1312146447627373, epsilon = 1e-10);
    assert!(a.calendar_gap.is_none() && a.volatility > b.volatility);
    assert_abs_diff_eq!(b.calendar_gap.expect("gap"), 0.026957147447002, epsilon = 1e-10);
    let price = |i: usize, k| f.surface().call_price(expiry(&c[i]), k);
    assert!(price(0, a.strike)?.amount() > price(1, b.strike)?.amount());
    Ok(())
}

#[test]
fn pooled_solution_uses_all_quotes_and_reports_local_errors() -> Test {
    let c = chains()?;
    let f = fit_option_surface(&inputs(&c), &GRID, Shared)?;
    assert_eq!(f.mode(), Shared);
    for row in f.rows() {
        let s = &row.smile;
        for (got, want) in s.weights().into_iter().zip([0.4045752315753431, 0.2887178863424739, 0.30670688208218294]) {
            assert_abs_diff_eq!(got, want, epsilon = 1e-10);
        }
        let r = s.residuals();
        assert!(r.iter().any(|v| v.outside > 0.0));
        let mse = r.iter().map(|v| v.scaled_error.powi(2)).sum::<f64>() / r.len() as f64;
        assert_abs_diff_eq!(s.scaled_rms(), mse.sqrt(), epsilon = 1e-12);
    }
    let mut i = inputs(&c);
    i[0].basis.floor = 10.0;
    let g = fit_option_surface(&i, &GRID, Shared)?;
    assert!((g.rows()[1].smile.weights()[1] - 0.45).abs() < 0.001);
    Ok(())
}

#[test]
fn interpolation_uses_normalized_calls_in_both_dimensions() -> Test {
    let c = chains()?;
    let f = fit_option_surface(&inputs(&c), &GRID, PerExpiry)?;
    let t = (expiry(&c[0]) + expiry(&c[1])) / 2;
    let k = 1.1 * 12500_f64.sqrt();
    let p = f.surface().call_price(t, k)?;
    assert_abs_diff_eq!(p.amount(), 8.231500458355995, epsilon = 1e-9);
    Ok(())
}

#[test]
fn three_tenors_compare_adjacent_rows() -> Test {
    let c = chains()?;
    let a = &c[0];
    let t = (expiry(a) + expiry(&c[1])) / 2;
    let m = a.calibration.markets.market(t)?;
    let mut q = Vec::new();
    for x in [0.75, 0.95, 1.05, 1.25] {
        let id = format!("mid-{x}");
        let o = EuropeanOption::new(id.clone(), 7, m.spot().pair().clone(), OptionType::Call, x * m.forward(), t, 1.0)?;
        let p = m.value(&o, 0.34, 1.0)?.quote_value;
        q.push((o, OptionQuote { instrument_id: id, bid: p.clone(), ask: p, ..a.rows[0].observation.clone() }));
    }
    let mid = calibrate_option_chain(&a.calibration, &q, a.zero_bid, a.max_volatility)?;
    let [l, r] = inputs(&c);
    let i = SurfaceInput::new(&mid, SmileBasis { core_vol: 0.34, ..basis() });
    let f = fit_option_surface(&[l, i, r], &GRID, PerExpiry)?;
    let gap = f.rows()[2].nodes[1].calendar_gap.expect("gap");
    assert_abs_diff_eq!(gap, 0.1312146447627373 - 0.11704503375689801, epsilon = 1e-10);
    Ok(())
}

#[test]
fn crossing_has_both_expiries_and_coordinate() -> Test {
    let c = chains()?;
    let mut i = inputs(&c);
    i[0].basis = SmileBasis { core_vol: 0.7, wide_vol: 1.2, ..basis() };
    for mode in [PerExpiry, Shared] {
        let result = fit_option_surface(&i, &[1.0, 1.1], mode);
        let Err(SurfaceFitError::Calendar { earlier, later, x, before, after }) = result else { panic!("missing crossing") };
        assert_eq!((earlier, later), (expiry(&c[0]), expiry(&c[1])));
        assert!(before > after);
        assert_abs_diff_eq!(x, 1.0, epsilon = 1e-15);
    }
    Ok(())
}

#[test]
fn wings_require_permission_for_each_row_and_side() -> Test {
    let c = chains()?;
    let mut i = inputs(&c);
    let grid = [0.7, 1.0, 1.3];
    assert!(fit_option_surface(&i, &grid, PerExpiry).is_err());
    i[0].left = WingPolicy::MixtureTo(85.0);
    assert!(fit_option_surface(&i, &grid, PerExpiry).is_err());
    i[0].right = WingPolicy::MixtureTo(165.0);
    let f = fit_option_surface(&i, &grid, PerExpiry)?;
    assert_eq!(f.rows()[0].nodes[0].region, StrikeRegion::LeftWing);
    assert_eq!(f.rows()[0].nodes[2].region, StrikeRegion::RightWing);
    assert_eq!(f.rows()[1].nodes[0].region, StrikeRegion::InRange);
    assert!(fit_option_surface(&i, &[0.6, 1.0], Shared).is_err());
    Ok(())
}

#[test]
fn grid_and_tenor_validation() -> Test {
    let c = chains()?;
    let i = inputs(&c);
    for x in [&[][..], &[1.0], &[1.0, 1.0], &[0.95, 0.9500000000000001], &[1.1, 1.0], &[0.0, 1.0], &[1.0, f64::NAN], &[1.0, f64::INFINITY]] {
        assert!(fit_option_surface(&i, x, Shared).is_err());
    }
    for rows in [&i[..0], &i[..1], &[i[1], i[0]], &[i[0], i[0]]] {
        assert!(fit_option_surface(rows, &GRID, PerExpiry).is_err());
    }
    Ok(())
}

#[test]
fn snapshot_identity_cap_and_evidence_are_bound() -> Test {
    let c = chains()?;
    let mut x = c.clone();
    x[1].calibration.calibration_id.push('x');
    assert!(fit_smooth_smile(&x[1], basis()).is_ok());
    assert!(fit_option_surface(&inputs(&x), &GRID, Shared).is_err());
    let mut x = c.clone();
    x[1].max_volatility = 2.0;
    assert!(fit_option_surface(&inputs(&x), &GRID, PerExpiry).is_err());
    let mut x = c;
    x[1].rows[0].mid.quote_per_contract += 0.01;
    assert!(fit_option_surface(&inputs(&x), &GRID, Shared).is_err());
    Ok(())
}

#[test]
fn solver_cap_is_never_widened() -> Test {
    let mut c = chains()?;
    for chain in &mut c {
        let q: Vec<_> = chain.rows.iter().map(|r| (r.option.clone(), r.observation.clone())).collect();
        *chain = calibrate_option_chain(&chain.calibration, &q, chain.zero_bid, 0.55)?;
    }
    let mut i = inputs(&c);
    assert!(fit_option_surface(&i, &GRID, PerExpiry).is_ok());
    for row in &mut i {
        row.basis = SmileBasis { core_vol: 0.65, wide_vol: 0.8, ..basis() };
    }
    assert!(fit_option_surface(&i, &GRID, Shared).is_err());
    Ok(())
}

#[test]
fn projected_grid_stays_bounded() -> Test {
    let c = chains()?;
    let f = fit_option_surface(&inputs(&c), &GRID, Shared)?;
    let t = expiry(&c[1]);
    assert!(f.surface().call_price(t, 125.0).is_err());
    assert!(f.surface().call_price(t + 1, 100.0).is_err());
    assert!(f.rows()[1].smile.call_price(125.0).is_ok());
    Ok(())
}

#[test]
fn option_books_keep_native_and_quote_values_separate() -> Test {
    let c = chains()?;
    let f = fit_option_surface(&inputs(&c), &GRID, PerExpiry)?;
    let o = c[0].rows[3].option.clone().with_settlement(OptionSettlement::Base);
    let p = [SurfacePosition::new(o, -4.0)?, SurfacePosition::new(c[1].rows[3].option.clone(), 4.0)?];
    let book = value_option_book(f.surface(), &p)?;
    let risk = risk_option_book(f.surface(), &p)?;
    assert_eq!(risk.expiries.len(), 2);
    assert_eq!(risk.quote_value, book.quote_value);
    assert_eq!(risk.quote_spot_greeks, book.quote_spot_greeks);
    assert_eq!(book.legs[0].settlement_value.currency().code(), "BTC");
    assert_eq!(book.legs[1].settlement_value.currency().code(), "USD");
    assert_abs_diff_eq!(book.legs[0].settlement_value.amount() * 80.0, book.legs[0].quote_value.amount(), epsilon = 1e-10);
    assert_abs_diff_eq!(book.quote_value.amount(), 10.497171581018987 - 11.656342558099304, epsilon = 1e-9);
    Ok(())
}
