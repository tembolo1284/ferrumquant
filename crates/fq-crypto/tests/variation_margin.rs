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

fn fill(c: &ContractSpec, t: u64, n: i64, price: f64) -> FuturesFill {
    FuturesFill { contract: c.clone(), fill_id: format!("f{t}"), effective_unix_ms: t, available_unix_ms: t + 1, signed_lots: n, price }
}
fn pos(n: i64, f: &[FuturesFill]) -> FuturesPosition<'_> {
    FuturesPosition { opening_lots: n, contracts_per_lot: 1.0, fills: f }
}
fn replay(c: &ContractSpec, n: i64, f: &[FuturesFill]) -> Result<PositionReport, CryptoError> {
    let (a, e) = path(c);
    position_margin(c, "idx", pos(n, f), &a, &e, 31, None)
}

#[test]
fn partial_then_reverse() {
    let c = spec("USDC", Linear);
    let f = [fill(&c, 15, 1, 110.0), fill(&c, 25, 3, 100.0)];
    let r = replay(&c, -2, &f).expect("path");
    assert_eq!(r, replay(&c, -2, &f).expect("again"));
    assert_eq!(r.flows.len(), 2);
    near(&r.due_by_cutoff, -17.5);
    near(&r.due_later, -7.5);
    near(&r.peak_shortfall, 25.0);
    let a = &r.changes[0];
    let b = &r.changes[1];
    assert_eq!((a.before_lots, a.after_lots, a.closed_lots, a.opened_lots, a.settlement_sequence), (-2, -1, 1, 0, 8));
    assert_eq!((b.before_lots, b.after_lots, b.closed_lots, b.opened_lots, b.settlement_sequence), (-1, 2, 1, 2, 9));
    assert_eq!(r.remaining_lots, 0);
}

#[test]
fn independent_fill_to_final_mark_grid() {
    for q in ["USD", "USDC", "USDT", "EUR"] {
        for style in [Linear, Inverse] {
            let c = spec(q, style);
            let (a, mut e) = path(&c);
            for n in -2..=2 {
                for d in [-3, -1, 1, 3] {
                    for p in [50.0, 100.0, 160.0] {
                        e[1].mark.price = p;
                        let f = [fill(&c, 13, d, 110.0), fill(&c, 17, -1, 95.0), fill(&c, 25, 2, 120.0)];
                        let x = FuturesPosition { contracts_per_lot: 0.25, ..pos(n, &f) };
                        let r = position_margin(&c, "idx", x, &a, &e, 31, None).expect("grid");
                        let value = |lots: i64, b: f64| lots as f64 * 0.25 * (p - b) * if style == Linear { 0.5 } else { 50.0 / (b * p) };
                        near(&r.net_native, value(n, 100.0) + value(d, 110.0) + value(-1, 95.0) + value(2, 120.0));
                        assert_eq!(r.net_native.currency().code(), if style == Linear { q } else { "BTC" });
                    }
                }
            }
        }
    }
}

#[test]
fn flat_round_trip_has_one_payment() {
    let c = spec("USD", Linear);
    let r = replay(&c, 0, &[fill(&c, 12, 2, 105.0), fill(&c, 15, -2, 113.0)]).expect("round trip");
    near(&r.flows[0].amount, 8.0);
    near(&r.flows[1].amount, 0.0);
    near(&r.net_native, 8.0);
}

#[test]
fn restart_from_partial_close() {
    let c = spec("USD", Inverse);
    let (a, e) = path(&c);
    let f = [fill(&c, 15, -1, 110.0), fill(&c, 25, -3, 101.0)];
    let first = position_margin(&c, "idx", pos(2, &f[..1]), &a, &e[..1], 21, None).expect("prefix");
    assert_eq!(first.remaining_lots, 1);
    let rest = position_margin(&c, "idx", pos(first.remaining_lots, &f[1..]), &e[0].mark, &e[1..], 31, None).expect("suffix");
    let full = replay(&c, 2, &f).expect("full");
    near(&full.net_native, first.net_native.amount() + rest.net_native.amount());
    assert_eq!(full.changes[1], rest.changes[0]);
}

#[test]
fn fixed_api_parity() {
    for style in [Linear, Inverse] {
        let c = spec("EUR", style);
        let (a, e) = path(&c);
        let old = run(&c, &a, &e).expect("fixed");
        let new = replay(&c, -2, &[]).expect("path");
        assert_eq!(old.flows, new.flows);
        assert_eq!(old.net_quote_at_cutoff, new.net_quote_at_cutoff);
        assert_eq!(old.peak_shortfall, new.peak_shortfall);
    }
}

#[test]
fn inverse_translation_once_after_close() {
    let c = spec("USDT", Inverse);
    let (a, e) = path(&c);
    let s = SpotQuote::new(c.pair().clone(), 90.0, 31).expect("spot");
    let r = position_margin(&c, "idx", pos(2, &[fill(&c, 15, -2, 125.0)]), &a, &e, 31, Some(&s)).expect("close");
    near(&r.net_native, 0.2);
    near(&r.flows[1].amount, 0.0);
    near(&r.net_quote_at_cutoff.expect("quote"), 18.0);
}

#[test]
fn reject_ambiguous_fill_order_and_boundaries() {
    let c = spec("USD", Linear);
    for t in [9, 10, 20, 30, 31] {
        assert!(replay(&c, 1, &[fill(&c, t, 1, 110.0)]).is_err());
    }
    for t in [14, 15] {
        let mut b = fill(&c, t, 2, 111.0);
        b.fill_id = "another".into();
        assert!(replay(&c, 1, &[fill(&c, 15, 1, 110.0), b]).is_err());
    }
    let (a, e) = path(&c);
    assert!(position_margin(&c, "idx", pos(1, &[fill(&c, 22, 1, 110.0)]), &a, &e[..1], 24, None).is_err());
}

#[test]
fn reject_wrong_fill_and_duplicate_across_marks() {
    let c = spec("USD", Linear);
    assert!(replay(&c, 1, &[fill(&spec("USDC", Linear), 15, 1, 110.0)]).is_err());
    for id in ["", "bad id", "f15"] {
        let mut b = fill(&c, 25, 2, 105.0);
        b.fill_id = id.into();
        assert!(replay(&c, 1, &[fill(&c, 15, -1, 90.0), b]).is_err());
    }
}

#[test]
fn late_fill_uses_knowledge_cutoff() {
    let c = spec("USD", Linear);
    for t in [14, 31, 32] {
        let mut f = fill(&c, 15, 1, 110.0);
        f.available_unix_ms = t;
        assert_eq!(replay(&c, 1, &[f]).is_ok(), t == 31);
    }
}

#[test]
fn reject_invalid_lots_and_prices() {
    let c = spec("USD", Linear);
    let (a, e) = path(&c);
    for q in [0, i64::MIN, i64::MAX, (1_i64 << 53) - 1] {
        assert!(replay(&c, 1, &[fill(&c, 15, q, 90.0)]).is_err());
    }
    for x in [0.0, -1.0, f64::NAN, f64::INFINITY, f64::MAX] {
        let p = FuturesPosition { contracts_per_lot: x, ..pos(3, &[]) };
        assert!(position_margin(&c, "idx", p, &a, &e, 31, None).is_err());
        assert!(replay(&c, 4, &[fill(&c, 15, 1, x)]).is_err());
    }
}
