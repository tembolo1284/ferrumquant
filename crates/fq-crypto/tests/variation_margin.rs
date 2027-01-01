use Payoff::{Inverse, Linear};
use approx::assert_abs_diff_eq;
use fq_crypto::*;

fn spec(q: &str, style: Payoff) -> ContractSpec {
    let p = AssetPair::new(Asset::new("BTC").expect("BTC"), Asset::new(q).expect("quote")).expect("pair");
    ContractSpec::new("test", 1, p, ContractKind::DatedFuture { expiry_unix_ms: 30 }, style, if style == Linear { 0.5 } else { 50.0 }).expect("spec")
}
fn path(c: &ContractSpec) -> (SettlementMark, Vec<MarginEvent>) {
    let mark =
        |sequence, t, price| SettlementMark { contract: c.clone(), source_id: "idx".into(), sequence, effective_unix_ms: t, available_unix_ms: t + 1, price };
    (mark(7, 10, 100.0), vec![MarginEvent { mark: mark(8, 20, 125.0), due_unix_ms: 21 }, MarginEvent { mark: mark(9, 30, 80.0), due_unix_ms: 32 }])
}
fn run(c: &ContractSpec, a: &SettlementMark, e: &[MarginEvent]) -> Result<VariationReport, CryptoError> {
    variation_margin(c, "idx", -2.0, a, e, 31, None)
}
fn near(x: &Money, y: f64) {
    assert_abs_diff_eq!(x.amount(), y, epsilon = 1e-12);
}

#[test]
fn signed_grid_and_independent_endpoint_identity() {
    for q in ["USD", "USDC", "USDT", "EUR"] {
        for style in [Linear, Inverse] {
            let c = spec(q, style);
            let (a, mut e) = path(&c);
            for n in [-3.5, -1.0, 1.0, 3.5] {
                for p in [50.0, 100.0, 160.0] {
                    e[1].mark.price = p;
                    let r = variation_margin(&c, "idx", n, &a, &e, 32, None).expect("grid");
                    let units = if style == Linear { 0.5 } else { 50.0 / (100.0 * p) };
                    near(&r.net_native, n * (p - 100.0) * units);
                    near(&r.due_later, 0.0);
                    assert_eq!(r.net_native.currency().code(), if style == Linear { q } else { "BTC" });
                    assert_eq!(r.net_quote_at_cutoff.is_some(), style == Linear);
                }
            }
        }
    }
}

#[test]
fn profitable_short_needs_cash_before_recovery() {
    let c = spec("USDC", Linear);
    let (a, e) = path(&c);
    let r = run(&c, &a, &e).expect("margin");
    near(&r.due_by_cutoff, -25.0);
    near(&r.due_later, 45.0);
    near(&r.peak_shortfall, 25.0);
    near(&r.net_native, 20.0);
    assert_eq!(r.flows[1].cumulative, r.net_native);
    assert_eq!(r, run(&c, &a, &e).expect("replay"));
    let long = variation_margin(&c, "idx", 2.0, &a, &e, 32, None).expect("long");
    near(&long.peak_shortfall, 20.0);
    near(&long.due_by_cutoff, -20.0);
}

#[test]
fn inverse_translation_never_resets_the_basis() {
    let c = spec("USD", Inverse);
    let (a, e) = path(&c);
    let s = SpotQuote::new(c.pair().clone(), 90.0, 31).expect("spot");
    let r = variation_margin(&c, "idx", -2.0, &a, &e, 31, Some(&s)).expect("inverse");
    near(&r.flows[0].amount, -0.2);
    near(&r.flows[1].amount, 0.45);
    near(&r.peak_shortfall, 0.2);
    near(&r.net_quote_at_cutoff.expect("USD"), 22.5);
    assert_eq!(r.net_native, run(&c, &a, &e).expect("native").net_native);
}

#[test]
fn partition_reuses_last_mark_without_double_counting() {
    let c = spec("USD", Inverse);
    let (a, e) = path(&c);
    let first = variation_margin(&c, "idx", -2.0, &a, &e[..1], 21, None).expect("prefix");
    let rest = run(&c, &e[0].mark, &e[1..]).expect("suffix");
    near(&first.due_by_cutoff, -0.2);
    near(&rest.due_by_cutoff, 0.0);
    near(&run(&c, &a, &e).expect("full").net_native, first.net_native.amount() + rest.net_native.amount());
}

#[test]
fn bind_every_mark_to_the_exact_specification() {
    let c = spec("USD", Linear);
    let (a, e) = path(&c);
    for other in [
        spec("USDT", Linear),
        spec("USD", Inverse),
        ContractSpec::new("other", 1, c.pair().clone(), c.kind(), Linear, 0.5).expect("id"),
        ContractSpec::new("test", 2, c.pair().clone(), c.kind(), Linear, 0.5).expect("version"),
        ContractSpec::new("test", 1, c.pair().clone(), c.kind(), Linear, 1.0).expect("multiplier"),
        ContractSpec::new("test", 1, c.pair().clone(), ContractKind::DatedFuture { expiry_unix_ms: 40 }, Linear, 0.5).expect("expiry"),
    ] {
        let (bad, mut events) = path(&other);
        assert!(run(&c, &bad, &e).is_err());
        events[0] = e[0].clone();
        assert!(run(&c, &a, &events).is_err());
    }
}

#[test]
fn reject_untrusted_source_or_missing_events() {
    let c = spec("USD", Linear);
    let (mut a, mut e) = path(&c);
    assert!(run(&c, &a, &[]).is_err());
    e[1].mark.source_id = "spot".into();
    assert!(run(&c, &a, &e).is_err());
    a.source_id = "bad id".into();
    e[0].mark.source_id = a.source_id.clone();
    assert!(variation_margin(&c, "bad id", 1.0, &a, &e[..1], 21, None).is_err());
}

#[test]
fn reject_duplicates_gaps_and_reversed_clocks() {
    let c = spec("USD", Linear);
    let (a, e) = path(&c);
    for seq in [7, 8, 10] {
        let mut x = e.clone();
        x[1].mark.sequence = seq;
        assert!(run(&c, &a, &x).is_err());
    }
    let mut x = e.clone();
    x[0].mark.effective_unix_ms = 10;
    assert!(run(&c, &a, &x).is_err());
    let mut x = e.clone();
    x[0].due_unix_ms = 32;
    assert!(run(&c, &a, &x).is_err());
    x[0].due_unix_ms = 19;
    assert!(run(&c, &a, &x).is_err());
}

#[test]
fn availability_controls_replay_even_after_due() {
    let c = spec("USD", Linear);
    let (mut a, mut e) = path(&c);
    e[1].mark.available_unix_ms = 35;
    assert!(run(&c, &a, &e).is_err());
    let r = variation_margin(&c, "idx", -2.0, &a, &e, 35, None).expect("late");
    near(&r.due_by_cutoff, 20.0);
    e[1].mark.available_unix_ms = 29;
    assert!(run(&c, &a, &e).is_err());
    a.available_unix_ms = 22;
    assert!(variation_margin(&c, "idx", 1.0, &a, &e[..1], 23, None).is_err());
}

#[test]
fn no_final_mark_fallback_or_post_expiry_settlement() {
    let c = spec("USD", Inverse);
    let (a, mut e) = path(&c);
    let s = SpotQuote::new(c.pair().clone(), 80.0, 31).expect("spot");
    assert!(variation_margin(&c, "idx", 1.0, &a, &e[..1], 31, Some(&s)).is_err());
    e[1].mark.effective_unix_ms = 31;
    assert!(run(&c, &a, &e).is_err());
}

#[test]
fn reject_wrong_currency_or_spot_clock() {
    let c = spec("USD", Inverse);
    let (a, e) = path(&c);
    for (q, t) in [("USDC", 31), ("USD", 30), ("USD", 32)] {
        let s = SpotQuote::new(spec(q, Inverse).pair().clone(), 90.0, t).expect("spot");
        assert!(variation_margin(&c, "idx", 1.0, &a, &e, 31, Some(&s)).is_err());
    }
}

#[test]
fn reject_bad_numbers_and_overflow() {
    let c = spec("USD", Linear);
    let (a, e) = path(&c);
    for n in [0.0, f64::INFINITY, f64::NAN, f64::MAX] {
        assert!(variation_margin(&c, "idx", n, &a, &e, 31, None).is_err());
    }
    for price in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        let mut x = e.clone();
        x[1].mark.price = price;
        assert!(run(&c, &a, &x).is_err());
    }
}

#[test]
fn reject_perpetual_and_sequence_wrap() {
    let c = spec("USD", Linear);
    let p = ContractSpec::new("test", 1, c.pair().clone(), ContractKind::Perpetual, Linear, 0.5).expect("perp");
    let (a, e) = path(&p);
    assert!(run(&p, &a, &e).is_err());
    let (mut a, mut e) = path(&c);
    a.sequence = u64::MAX;
    e[0].mark.sequence = 0;
    e[1].mark.sequence = 1;
    assert!(run(&c, &a, &e).is_err());
}
