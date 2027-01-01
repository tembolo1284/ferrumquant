use approx::assert_abs_diff_eq;
use fq_crypto::*;

fn asset(s: &str) -> Asset {
    Asset::new(s).expect("asset")
}
fn money(s: &str, x: f64) -> Money {
    Money::new(x, asset(s)).expect("amount")
}
fn lot(id: &str, s: &str, x: f64) -> CollateralLot {
    CollateralLot { lot_id: id.into(), quantity: money(s, x) }
}
fn quote(a: &str, b: &str, kind: QuoteInstrument, t: u64, u: u64) -> PriceObservation {
    PriceObservation::new(
        "mark",
        1,
        AssetPair::new(asset(a), asset(b)).expect("pair"),
        kind,
        BidAsk::new(0.98, 1.02).expect("prices"),
        "feed",
        ObservationTimes { source_unix_ms: t, received_unix_ms: u },
    )
    .expect("observation")
}
fn terms(s: &str, h: u16, k: u16, d: u16) -> CollateralTerms {
    let spot = (s != "USD").then(|| quote(s, "USD", QuoteInstrument::Spot, 90, 96));
    CollateralTerms { asset: asset(s), spot, haircut_bps: h, stressed_haircut_bps: k, price_drop_bps: d }
}
fn run(l: &[CollateralLot], t: &[CollateralTerms]) -> Result<CollateralReport, CryptoError> {
    collateral_coverage(&money("USD", 100.0), l, t, "feed", QuoteWindow::new(100, 10, 4))
}
fn near(x: &Money, y: f64) {
    assert_abs_diff_eq!(x.amount(), y, epsilon = 1e-10);
}

#[test]
fn bid_haircuts_and_stress_are_separate() {
    let r = run(&[lot("a", "USD", 10.0), lot("b", "USDC", 100.0)], &[terms("USD", 0, 0, 0), terms("USDC", 200, 1000, 1000)]).expect("mixed");
    near(&r.base.gross, 108.0);
    near(&r.base.haircut, 1.96);
    near(&r.base.surplus, 6.04);
    near(&r.base.shortfall, 0.0);
    near(&r.stressed.gross, 98.2);
    near(&r.stressed.adjusted, 89.38);
    near(&r.stressed.shortfall, 10.62);
    near(&r.stressed.surplus, 0.0);
    assert_eq!(r.lines[1].lot.quantity.currency(), &asset("USDC"));
    assert_eq!(r.lines[1].gross.currency(), &asset("USD"));
}

#[test]
fn independent_integer_grid() {
    for a in ["BTC", "ETH", "USDC", "USDT", "EUR"] {
        for n in [1, 25, 300] {
            for h in [0, 1, 1500, 9999, 10000] {
                for d in [0, 2500, 9999, 10000] {
                    let r = run(&[lot("a", a, f64::from(n))], &[terms(a, h, h, d)]).expect("grid");
                    let units = i64::from(n) * 98 * i64::from(10000 - h) * i64::from(10000 - d);
                    near(&r.stressed.adjusted, units as f64 / 1e10);
                    assert!(r.stressed.adjusted.amount() <= r.base.adjusted.amount());
                    assert!(r.stressed.shortfall.amount() >= r.base.shortfall.amount());
                }
            }
        }
    }
}

#[test]
fn canonical_lots_share_one_mark() {
    let mut l = [lot("z", "EUR", 12.0), lot("a", "USD", 7.0), lot("b", "EUR", 3.0)];
    let mut t = [terms("EUR", 100, 200, 0), terms("USD", 0, 0, 0)];
    let r = run(&l, &t).expect("pool");
    l.reverse();
    t.reverse();
    assert_eq!(r, run(&l, &t).expect("repeat"));
    near(&r.base.gross, 21.7);
}

#[test]
fn empty_pool_and_zero_requirement() {
    near(&run(&[], &[]).expect("empty").base.shortfall, 100.0);
    let r = collateral_coverage(
        &money("EUR", 0.0),
        &[lot("a", "EUR", 8.0)],
        &[CollateralTerms { asset: asset("EUR"), spot: None, haircut_bps: 0, stressed_haircut_bps: 10000, price_drop_bps: 0 }],
        "feed",
        QuoteWindow::new(1, 0, 0),
    )
    .expect("cash");
    assert_eq!(r.base.surplus, money("EUR", 8.0));
    near(&r.stressed.adjusted, 0.0);
}

#[test]
fn peak_margin_is_an_explicit_requirement() {
    let pair = AssetPair::new(asset("BTC"), asset("USD")).expect("pair");
    let c = ContractSpec::new("future", 1, pair, ContractKind::DatedFuture { expiry_unix_ms: 90 }, Payoff::Linear, 1.0).expect("future");
    let mark =
        |sequence, t, price| SettlementMark { contract: c.clone(), source_id: "index".into(), sequence, effective_unix_ms: t, available_unix_ms: t, price };
    let e = [MarginEvent { mark: mark(1, 70, 125.0), due_unix_ms: 71 }, MarginEvent { mark: mark(2, 90, 80.0), due_unix_ms: 91 }];
    let vm = variation_margin(&c, "index", -1.0, &mark(0, 50, 100.0), &e, 100, None).expect("path");
    near(&vm.net_native, 20.0);
    let r = collateral_coverage(&vm.peak_shortfall, &[lot("cash", "USD", 25.0)], &[terms("USD", 0, 2000, 0)], "feed", QuoteWindow::new(100, 0, 0))
        .expect("coverage");
    near(&r.base.shortfall, 0.0);
    near(&r.stressed.shortfall, 5.0);
}

#[test]
fn reject_crosses_proxies_and_wrong_source() {
    let l = [lot("a", "USDC", 1.0)];
    for (a, b, kind) in [
        ("USD", "USDC", QuoteInstrument::Spot),
        ("USDC", "EUR", QuoteInstrument::Spot),
        ("USDT", "USD", QuoteInstrument::Spot),
        ("USDC", "USD", QuoteInstrument::Forward { expiry_unix_ms: 200 }),
    ] {
        let mut t = terms("USDC", 0, 0, 0);
        t.spot = Some(quote(a, b, kind, 90, 96));
        assert!(run(&l, &[t]).is_err());
    }
    assert!(collateral_coverage(&money("USD", 1.0), &l, &[terms("USDC", 0, 0, 0)], "other", QuoteWindow::new(100, 10, 4)).is_err());
}

#[test]
fn no_peg_or_cash_repricing() {
    let mut t = terms("USDT", 0, 0, 0);
    t.spot = None;
    assert!(run(&[lot("a", "USDT", 1.0)], &[t]).is_err());
    assert!(run(&[lot("a", "USD", 1.0)], &[terms("USD", 0, 0, 1)]).is_err());
}

#[test]
fn reject_unavailable_stale_and_reversed_clocks() {
    for (a, b) in [(89, 96), (90, 95), (99, 98), (100, 101), (101, 101)] {
        let mut t = terms("BTC", 0, 0, 0);
        t.spot = Some(quote("BTC", "USD", QuoteInstrument::Spot, a, b));
        assert!(run(&[lot("a", "BTC", 1.0)], &[t]).is_err());
    }
}

#[test]
fn reject_missing_duplicate_and_unused_terms() {
    let l = [lot("a", "USD", 1.0)];
    let t = terms("USD", 0, 0, 0);
    assert!(run(&l, &[]).is_err());
    assert!(run(&l, &[t.clone(), t.clone()]).is_err());
    assert!(run(&l, &[t, terms("USDC", 0, 0, 0)]).is_err());
}

#[test]
fn reject_bad_lots_and_requirement() {
    let t = [terms("USD", 0, 0, 0)];
    for l in [lot("", "USD", 1.0), lot("x y", "USD", 1.0), lot("x", "USD", 0.0), lot("x", "USD", -1.0)] {
        assert!(run(&[l], &t).is_err());
    }
    assert!(run(&[lot("x", "USD", 1.0), lot("x", "USD", 2.0)], &t).is_err());
    assert!(collateral_coverage(&money("USD", -1.0), &[], &[], "feed", QuoteWindow::new(1, 1, 1)).is_err());
}

#[test]
fn reject_bad_stress() {
    for (h, k, d) in [(100, 99, 0), (0, 10001, 0), (0, 0, 10001)] {
        assert!(run(&[lot("a", "BTC", 1.0)], &[terms("BTC", h, k, d)]).is_err());
    }
}

#[test]
fn reject_overflow() {
    assert!(run(&[lot("a", "USD", f64::MAX), lot("b", "USD", f64::MAX)], &[terms("USD", 0, 0, 0)]).is_err());
}
