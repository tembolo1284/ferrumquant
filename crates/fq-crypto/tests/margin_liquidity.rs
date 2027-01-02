use approx::assert_abs_diff_eq;
use fq_crypto::*;

const D: u64 = 86_400_000;
fn asset(s: &str) -> Asset {
    Asset::new(s).expect("asset")
}
fn cash(s: &str, n: f64) -> Money {
    Money::new(n, asset(s)).expect("money")
}
fn mark(seq: u64, p: f64) -> SettlementMark {
    let pair = AssetPair::new(asset("BTC"), asset("USD")).expect("pair");
    let contract = ContractSpec::new("f", 1, pair, ContractKind::DatedFuture { expiry_unix_ms: 8 * D }, Payoff::Linear, 1.0).expect("contract");
    SettlementMark { contract, source_id: "s".into(), sequence: seq, effective_unix_ms: seq * D, available_unix_ms: seq * D, price: p }
}
fn event(seq: u64, p: f64) -> MarginEvent {
    MarginEvent { mark: mark(seq, p), due_unix_ms: seq * D }
}
fn terms(unit: &str, opening: f64, limit: f64, lag: u64, r: f64) -> LiquidityTerms {
    let borrowing =
        FinancingCurve::new("curve", asset(unit), 0, RateConvention::Continuous, vec![RateNode { maturity_unix_ms: 6 * D, annual_rate: r }]).expect("curve");
    LiquidityTerms { opening_cash: cash(unit, opening), credit_limit: cash(unit, limit), borrowing, receipt_delay_ms: lag, horizon_unix_ms: 6 * D }
}
fn flat() -> LiquidityTerms {
    terms("USD", 0.0, 0.0, 0, 0.0)
}
fn replay(e: &[MarginEvent], t: &LiquidityTerms) -> Result<LiquidityReport, CryptoError> {
    let pos = FuturesPosition { opening_lots: 1, contracts_per_lot: 1.0, fills: &[] };
    margin_liquidity(&mark(0, 100.0).contract, "s", pos, &mark(0, 100.0), e, 2 * D, t)
}
fn near(x: &Money, y: f64) {
    assert_abs_diff_eq!(x.amount(), y, epsilon = 1e-10);
}

#[test]
fn compare_integer_cash_ledger() {
    for a in [-30, -10, 0, 10, 30] {
        for b in [-30, -10, 0, 10, 30] {
            for opening in [0, 15, 60] {
                for limit in [0, 10, 25] {
                    for lag in 0..=3 {
                        let e = [event(1, f64::from(100 + a)), event(2, f64::from(100 + a + b))];
                        let t = terms("USD", f64::from(opening), f64::from(limit), lag * D, 0.0);
                        let r = replay(&e, &t).expect("ledger");
                        let mut balance = opening;
                        let mut peak = 0;
                        let mut first = None;
                        for day in 1..=6 {
                            for (due, x) in [(1, a), (2, b)] {
                                if day == due && x < 0 {
                                    balance += x;
                                }
                            }
                            peak = peak.max(-balance);
                            if -balance > limit {
                                first.get_or_insert(day * D);
                            }
                            for (due, x) in [(1, a), (2, b)] {
                                if day == due + lag && x > 0 {
                                    balance += x;
                                }
                            }
                            if day == 2 {
                                near(&r.balance_at_cutoff, f64::from(balance));
                            }
                        }
                        near(&r.peak_credit, f64::from(peak));
                        near(&r.peak_shortfall, f64::from((peak - limit).max(0)));
                        near(&r.closing_balance, f64::from(balance));
                        assert_eq!(r.first_gap_check_unix_ms, first);
                    }
                }
            }
        }
    }
}

#[test]
fn interest_alone_can_breach_before_repayment() {
    let t = terms("USD", 5.0, 20.0, 0, 0.365);
    let r = replay(&[event(1, 75.0), event(2, 120.0)], &t).expect("profit");
    let cost = 20.0 * 0.001_f64.exp_m1();
    near(&r.total_interest, cost);
    near(&r.peak_shortfall, cost);
    near(&r.net_after_financing, 20.0 - cost);
    near(&r.closing_balance, 25.0 - cost);
    assert_eq!(r.first_gap_check_unix_ms, Some(2 * D));
}

#[test]
fn debit_first_on_tied_receipt() {
    let r = replay(&[event(1, 120.0), event(2, 105.0)], &terms("USD", 0.0, 10.0, D, 0.0)).expect("tie");
    let s = &r.steps[1];
    near(&s.debit, 15.0);
    near(&s.receipt, 20.0);
    near(&s.shortfall, 5.0);
    near(&s.closing_balance, 5.0);
    near(&r.margin.peak_shortfall, 0.0);
}

#[test]
fn delayed_credit_and_tail_interest() {
    let t = terms("USD", 0.0, 11.0, 2 * D, 0.365);
    let r = replay(&[event(1, 80.0), event(2, 90.0)], &t).expect("delayed");
    near(&r.balance_at_cutoff, -20.0 * 0.001_f64.exp());
    let debt = (20.0 * 0.003_f64.exp() - 10.0) * 0.002_f64.exp();
    near(&r.closing_balance, -debt);
    near(&r.total_interest, debt - 10.0);
    assert_eq!(r, replay(&[event(1, 80.0), event(2, 90.0)], &t).expect("repeat"));
}

#[test]
fn simple_curve_uses_interval_ratios() {
    let mut t = flat();
    t.borrowing = FinancingCurve::new(
        "simple",
        asset("USD"),
        0,
        RateConvention::Simple,
        [1, 3, 6].map(|d| RateNode { maturity_unix_ms: d * D, annual_rate: 0.365 }).to_vec(),
    )
    .expect("simple");
    let r = replay(&[event(1, 70.0)], &t).expect("interval");
    assert_eq!(r.steps.iter().map(|x| x.unix_ms).collect::<Vec<_>>(), [D, 2 * D, 3 * D, 6 * D]);
    near(&r.peak_credit, 30.0 * 1.006 / 1.001);
}

#[test]
fn known_future_call_is_not_cash_at_cutoff() {
    let mut e = event(1, 60.0);
    e.due_unix_ms = 4 * D;
    let r = replay(&[e], &terms("USD", 5.0, 35.0, 0, 0.0)).expect("projection");
    near(&r.balance_at_cutoff, 5.0);
    near(&r.closing_balance, -35.0);
    assert_eq!(r.first_gap_check_unix_ms, None);
}

#[test]
fn inverse_needs_native_financing() {
    let mut m = mark(0, 100.0);
    m.contract = ContractSpec::new("i", 1, m.contract.pair().clone(), m.contract.kind(), Payoff::Inverse, 100.0).expect("inverse");
    let mut e = event(1, 50.0);
    e.mark.contract = m.contract.clone();
    let pos = FuturesPosition { opening_lots: 1, contracts_per_lot: 1.0, fills: &[] };
    let run = |t: &LiquidityTerms| margin_liquidity(&m.contract, "s", pos, &m, std::slice::from_ref(&e), D, t);
    assert!(run(&flat()).is_err());
    let r = run(&terms("BTC", 0.25, 0.5, 0, 0.0)).expect("btc");
    assert_eq!(r.peak_shortfall, cash("BTC", 0.25));
}

#[test]
fn closed_lot_is_counted_once_and_must_be_known() {
    let m = mark(0, 100.0);
    for available in [D, D + 1] {
        let fills = [FuturesFill {
            contract: m.contract.clone(),
            fill_id: "x".into(),
            effective_unix_ms: 1,
            available_unix_ms: available,
            signed_lots: -1,
            price: 90.0,
        }];
        let pos = FuturesPosition { opening_lots: 1, contracts_per_lot: 1.0, fills: &fills };
        let r = margin_liquidity(&m.contract, "s", pos, &m, &[event(1, 50.0)], 2 * D, &flat());
        if available == D {
            near(&r.expect("closed").peak_credit, 10.0);
        } else {
            assert!(r.is_err());
        }
    }
}

#[test]
fn reject_late_marks_and_missing_sequences() {
    let mut e = event(1, 120.0);
    e.mark.available_unix_ms = D + 1;
    assert!(replay(&[e], &flat()).is_err());
    assert!(replay(&[event(2, 110.0)], &flat()).is_err());
}

#[test]
fn reject_negative_or_mismatched_balances() {
    for x in [cash("USD", -1.0), cash("USDC", 1.0), cash("USDT", 0.0), cash("EUR", 1.0)] {
        let e = [event(1, 80.0)];
        assert!(replay(&e, &LiquidityTerms { opening_cash: x.clone(), ..flat() }).is_err());
        assert!(replay(&e, &LiquidityTerms { credit_limit: x, ..flat() }).is_err());
    }
}

#[test]
fn reject_invalid_curve_or_horizon() {
    let e = [event(1, 80.0)];
    for end in [D, 6 * D + 1] {
        assert!(replay(&e, &LiquidityTerms { horizon_unix_ms: end, ..flat() }).is_err());
    }
    for (unit, start, rate) in [("USD", 1, 0.1), ("USDC", 0, 0.1), ("USD", 0, -0.1)] {
        let borrowing =
            FinancingCurve::new("rate", asset(unit), start, RateConvention::Continuous, vec![RateNode { maturity_unix_ms: 6 * D, annual_rate: rate }])
                .expect("curve");
        assert!(replay(&e, &LiquidityTerms { borrowing, ..flat() }).is_err());
    }
}

#[test]
fn reject_truncated_or_overflowing_cashflows() {
    for lag in [6 * D, u64::MAX] {
        assert!(replay(&[event(1, 120.0)], &LiquidityTerms { receipt_delay_ms: lag, ..flat() }).is_err());
    }
    let mut e = event(1, 70.0);
    e.due_unix_ms = 6 * D + 1;
    assert!(replay(&[e], &flat()).is_err());
    assert!(replay(&[event(1, f64::MAX)], &terms("USD", f64::MAX, 0.0, 0, 0.0)).is_err());
}
