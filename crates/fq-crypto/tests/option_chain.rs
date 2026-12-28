use ZeroBidPolicy::{Allow, Reject};
use approx::assert_abs_diff_eq;
use fq_crypto::*;
#[path = "../fixtures/option_chain.rs"]
mod data;
use data::{Input, chain};

type Test = Result<(), OptionError>;

fn set(x: &mut Input, b: f64, a: f64) {
    x.1.unit = PremiumUnit::PerBaseUnit;
    x.1.bid = Money::new(b, x.0.pair().quote().clone()).expect("bid");
    x.1.ask = Money::new(a, x.0.pair().quote().clone()).expect("ask");
}

#[test]
fn shuffled_chain_and_single_quotes_agree() -> Test {
    let (f, mut q) = chain()?;
    let r = calibrate_option_chain(&f, &q, Reject, 3.0)?;
    q.reverse();
    assert_eq!(r, calibrate_option_chain(&f, &q, Reject, 3.0)?);
    assert_eq!(r.rows.len(), 5);
    assert_eq!(r.selected.iter().map(|i| r.rows[*i].option.instrument_id()).collect::<Vec<_>>(), ["P80", "C100", "C130"]);
    for row in &r.rows {
        let one = calibrate_option_quote(&f, &row.option, &row.observation, Reject, 3.0)?;
        assert_eq!([one.bid, one.mid, one.ask], [row.bid, row.mid, row.ask]);
    }
    Ok(())
}

#[test]
fn per_base_parity_and_bounded_interpolation() -> Test {
    let (f, q) = chain()?;
    let r = calibrate_option_chain(&f, &q, Reject, 3.0)?;
    assert_eq!(r.parity.len(), 2);
    for p in r.parity {
        assert!(p.consistent);
        assert_abs_diff_eq!(p.low, -2.0, epsilon = 1e-12);
        assert_abs_diff_eq!(p.high, 2.0, epsilon = 1e-12);
    }
    for (s, price) in [(r.bid, 6.0), (r.mid, 7.0), (r.ask, 8.0)] {
        assert!(s.issues.is_empty());
        let smile = s.smile.expect("smile");
        assert_abs_diff_eq!(smile.call_price(115.0)?.amount(), price, epsilon = 1e-9);
        assert!(smile.call_price(140.0).is_err());
    }
    Ok(())
}

#[test]
fn nonzero_midpoint_gap_inside_spread_is_allowed() -> Test {
    let (f, mut q) = chain()?;
    set(&mut q[3], 20.0, 22.0);
    let r = calibrate_option_chain(&f, &q, Reject, 3.0)?;
    assert_abs_diff_eq!(r.parity[0].mid, 1.0, epsilon = 1e-12);
    assert!(r.mid.smile.is_some());
    Ok(())
}

#[test]
fn disjoint_parity_bands_block_all_sides() -> Test {
    let (f, mut q) = chain()?;
    for price in [17.0, 23.0] {
        set(&mut q[3], price, price);
        let r = calibrate_option_chain(&f, &q, Reject, 3.0)?;
        for side in [r.bid, r.mid, r.ask] {
            assert!(side.issues.contains(&ChainIssue::Parity(80.0)));
            assert!(side.smile.is_none());
            assert_eq!(side.nodes.len(), 3);
        }
    }
    Ok(())
}

#[test]
fn failed_ask_preserves_bid_and_mid() -> Test {
    let (f, mut q) = chain()?;
    set(&mut q[0], 3.0, 8.0);
    let r = calibrate_option_chain(&f, &q, Reject, 0.42)?;
    assert!(r.bid.smile.is_some() && r.mid.smile.is_some());
    assert!(r.ask.smile.is_none());
    assert!(r.ask.issues.contains(&ChainIssue::UnusableIv(130.0, IvOutcome::SearchLimit)));
    Ok(())
}

#[test]
fn minimum_does_not_switch_to_paired_call() -> Test {
    let (f, mut q) = chain()?;
    set(&mut q[1], 0.0, 5.0);
    assert!(calibrate_option_chain(&f, &q, Reject, 3.0).is_err());
    let r = calibrate_option_chain(&f, &q, Allow, 3.0)?;
    assert!(matches!(r.bid.nodes[0].1, IvOutcome::Minimum { .. }));
    assert!(r.bid.smile.is_none());
    assert!(r.mid.smile.is_some());
    Ok(())
}

#[test]
fn unequal_steps_use_slopes_for_convexity() -> Test {
    let (f, q) = chain()?;
    let mut calls = vec![q[3].clone(), q[2].clone(), q[0].clone()];
    for (row, p) in calls.iter_mut().zip([20.0, 16.0, 7.0]) {
        set(row, p, p);
    }
    let r = calibrate_option_chain(&f, &calls, Reject, 3.0)?;
    assert!(r.mid.smile.is_none());
    assert!(r.mid.issues.iter().any(|i| matches!(i, ChainIssue::NonConvex { .. })));
    set(&mut calls[1], 14.0, 14.0);
    assert!(calibrate_option_chain(&f, &calls, Reject, 3.0)?.mid.smile.is_some());
    Ok(())
}

#[test]
fn rising_or_flat_positive_tail_is_flagged() -> Test {
    let (f, mut q) = chain()?;
    set(&mut q[0], 10.0, 10.0);
    let r = calibrate_option_chain(&f, &q, Reject, 3.0)?;
    assert!(r.mid.issues.contains(&ChainIssue::NonDecliningTail(130.0)));
    set(&mut q[0], 12.0, 12.0);
    let r = calibrate_option_chain(&f, &q, Reject, 3.0)?;
    assert!(r.mid.issues.iter().any(|i| matches!(i, ChainIssue::Vertical { .. })));
    Ok(())
}

#[test]
fn duplicates_and_insufficient_strikes_fail() -> Test {
    let (f, q) = chain()?;
    let bad = |x: &[Input]| calibrate_option_chain(&f, x, Reject, 3.0).is_err();
    assert!(bad(&[]) && bad(&q[..1]) && bad(&[q[1].clone(), q[3].clone()]));
    let mut x = q.clone();
    x.push(q[0].clone());
    assert!(bad(&x));
    let o = &q[0].0;
    for (id, k) in [("another", 130.0), ("C130", 150.0)] {
        let spec = EuropeanOption::new(id, 7, o.pair().clone(), o.kind(), k, o.expiry_unix_ms(), 0.25)?;
        x[5] = (spec, OptionQuote { instrument_id: id.into(), ..q[0].1.clone() });
        assert!(bad(&x));
    }
    Ok(())
}

#[test]
fn every_row_and_the_fit_are_checked() -> Test {
    let (mut f, q) = chain()?;
    let o = &q[3].0;
    let eth = AssetPair::new(Asset::new("ETH")?, Asset::new("USD")?)?;
    for (pair, t) in [(eth, o.expiry_unix_ms()), (o.pair().clone(), o.expiry_unix_ms() - 1)] {
        let mut x = q.clone();
        x[3].0 = EuropeanOption::new("C80", 7, pair, o.kind(), 80.0, t, 0.25)?;
        assert!(calibrate_option_chain(&f, &x, Reject, 3.0).is_err());
    }
    let mut stale = q.clone();
    stale[3].1.times.source_unix_ms -= 1;
    assert!(calibrate_option_chain(&f, &stale, Reject, 3.0).is_err());
    f.lines[0].quote_discount += 0.1;
    assert!(calibrate_option_chain(&f, &q, Reject, 3.0).is_err());
    Ok(())
}

#[test]
fn zero_strike_boundary_and_steep_vertical() -> Test {
    let (f, q) = chain()?;
    let mut calls = [q[3].clone(), q[2].clone()];
    set(&mut calls[0], 30.0, 30.0);
    set(&mut calls[1], 16.0, 16.0);
    let r = calibrate_option_chain(&f, &calls, Reject, 3.0)?;
    assert!(matches!(r.mid.issues.as_slice(), [ChainIssue::NonConvex { .. }]));
    set(&mut calls[1], 10.0, 10.0);
    let r = calibrate_option_chain(&f, &calls, Reject, 3.0)?;
    assert!(r.mid.issues.iter().any(|i| matches!(i, ChainIssue::Vertical { .. })));
    Ok(())
}

#[test]
fn put_only_chain_uses_equivalent_calls() -> Test {
    let (f, q) = chain()?;
    let r = calibrate_option_chain(&f, &[q[4].clone(), q[1].clone()], Reject, 3.0)?;
    assert!(r.parity.is_empty());
    let s = r.mid.smile.expect("put smile");
    assert_abs_diff_eq!(s.call_price(90.0)?.amount(), 15.0, epsilon = 1e-9);
    Ok(())
}
