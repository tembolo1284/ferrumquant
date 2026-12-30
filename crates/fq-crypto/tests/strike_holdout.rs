use SurfaceWeights::PerExpiry;
use approx::assert_abs_diff_eq;
use fq_crypto::*;
#[path = "../fixtures/surface_fit.rs"]
mod data;
use data::*;
type Test = Result<(), Box<dyn std::error::Error>>;

fn split(index: usize) -> Result<([OptionChain; 2], ChainRow), OptionError> {
    let mut c = chains()?;
    let r = c[0].rows.remove(index);
    let q: Vec<_> = c[0].rows.iter().map(|x| (x.option.clone(), x.observation.clone())).collect();
    c[0] = calibrate_option_chain(&c[0].calibration, &q, c[0].zero_bid, c[0].max_volatility)?;
    Ok((c, r))
}

#[test]
fn recover_call_and_put_and_check_linear_control() -> Test {
    for i in [2, 3] {
        let (c, r) = split(i)?;
        let f = fit_option_surface(&inputs(&c), &GRID, PerExpiry)?;
        let a = score_unseen_strike(&f, &r.option, &r.observation)?;
        assert!(a.smooth.error.abs() < 1e-9 && a.linear.error > 0.01);
        assert_abs_diff_eq!(a.smooth.fitted * 0.25, a.prediction.quote_value.amount(), epsilon = 1e-12);
        if i == 3 {
            let mid = (8.131011039297427 + 7.5 * 0.8_f64.sqrt() + 9.169674616920698) / 2.0;
            assert_abs_diff_eq!(a.linear.fitted, mid, epsilon = 1e-9);
        }
    }
    Ok(())
}

#[test]
fn coin_per_contract_keeps_both_units() -> Test {
    let (c, r) = split(2)?;
    let f = fit_option_surface(&inputs(&c), &GRID, PerExpiry)?;
    let a = score_unseen_strike(&f, &r.option, &r.observation)?;
    let o = r.option.with_settlement(OptionSettlement::Base);
    let coin = |p: Money| Money::new(p.amount() * 0.25 / 80.0, o.pair().base().clone());
    let mut q = r.observation;
    q.unit = PremiumUnit::PerContract;
    q.bid = coin(q.bid)?;
    q.ask = coin(q.ask)?;
    let b = score_unseen_strike(&f, &o, &q)?;
    assert_abs_diff_eq!(b.smooth.mid, a.smooth.mid, epsilon = 1e-12);
    let p = b.prediction;
    assert_eq!(p.quote_value.currency().code(), "USD");
    assert_eq!(p.settlement_value.currency().code(), "BTC");
    assert_abs_diff_eq!(p.settlement_value.amount() * 80.0, p.quote_value.amount(), epsilon = 1e-12);
    Ok(())
}

#[test]
fn no_reuse_of_training_id_or_strike() -> Test {
    let (c, r) = split(3)?;
    let f = fit_option_surface(&inputs(&c), &GRID, PerExpiry)?;
    for (id, k) in [("fresh", 132.5), (c[1].rows[0].option.instrument_id(), 125.0)] {
        let o = EuropeanOption::new(id, 7, r.option.pair().clone(), OptionType::Put, k, r.option.expiry_unix_ms(), 0.25)?;
        let q = OptionQuote { instrument_id: id.into(), ..r.observation.clone() };
        assert!(matches!(score_unseen_strike(&f, &o, &q), Err(OptionError::Invalid("training ID or strike in holdout"))));
    }
    Ok(())
}

#[test]
fn wing_permission_cannot_turn_edge_into_holdout() -> Test {
    let (c, r) = split(0)?;
    let mut i = inputs(&c);
    i[0].left = WingPolicy::MixtureTo(85.0);
    let f = fit_option_surface(&i, &GRID, PerExpiry)?;
    assert!(score_unseen_strike(&f, &r.option, &r.observation).is_err());
    Ok(())
}

#[test]
fn crossing_beyond_the_grid_is_rejected() -> Test {
    let (c, r) = split(5)?;
    let mut i = inputs(&c);
    i[0].basis.core_vol = 0.463;
    let f = fit_option_surface(&i, &[0.98, 1.0], PerExpiry)?;
    assert!(matches!(score_unseen_strike(&f, &r.option, &r.observation), Err(OptionError::Invalid("calendar crossing at holdout K/F"))));
    Ok(())
}

#[test]
fn reject_bad_evidence() -> Test {
    let (c, r) = split(3)?;
    let f = fit_option_surface(&inputs(&c), &GRID, PerExpiry)?;
    let reject = |q: &OptionQuote| assert!(score_unseen_strike(&f, &r.option, q).is_err());
    let q = r.observation;
    reject(&OptionQuote { specification_version: 8, ..q.clone() });
    reject(&OptionQuote { times: ObservationTimes { source_unix_ms: 1, received_unix_ms: 1 }, ..q.clone() });
    for code in ["USDC", "USDT", "EUR", "USD"] {
        let b = Money::new(if code == "USD" { 200.0 } else { 11.0 }, Asset::new(code)?)?;
        reject(&OptionQuote { bid: b.clone(), ask: b, ..q.clone() });
    }
    Ok(())
}

#[test]
fn locked_spread_uses_the_training_floor() -> Test {
    let (c, r) = split(3)?;
    let f = fit_option_surface(&inputs(&c), &GRID, PerExpiry)?;
    let mut q = r.observation;
    q.ask = q.bid.clone();
    let a = score_unseen_strike(&f, &r.option, &q)?.smooth;
    assert_abs_diff_eq!(a.outside, 0.1, epsilon = 1e-9);
    assert_abs_diff_eq!(a.scaled_error, 10.0, epsilon = 1e-7);
    Ok(())
}
