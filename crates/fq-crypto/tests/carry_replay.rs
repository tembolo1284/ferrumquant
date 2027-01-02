use approx::assert_abs_diff_eq;
use fq_crypto::*;

const D: u64 = 86_400_000;
fn asset(s: &str) -> Asset {
    Asset::new(s).expect("asset")
}
fn pair(s: &str) -> AssetPair {
    AssetPair::new(asset("BTC"), asset(s)).expect("pair")
}
fn spot(p: f64, t: u64) -> SpotQuote {
    SpotQuote::new(pair("USD"), p, t).expect("spot")
}
fn contract(version: u64, style: Payoff) -> ContractSpec {
    ContractSpec::new("paper", version, pair("USD"), ContractKind::DatedFuture { expiry_unix_ms: 2 * D }, style, 0.5).expect("contract")
}
fn trade(exit: f64, fee: f64) -> CarryTrade {
    let x = ExecutionCosts::new(fee, 0.0, 0.0).expect("fee");
    CarryTrade {
        contract: contract(1, Payoff::Linear),
        short_contracts: 2.0,
        spot_entry: spot(100.0, 0),
        spot_exit: spot(exit, 2 * D),
        costs: StrategyCosts { spot_entry: x, spot_exit: x, hedge_entry: x, hedge_exit: x },
    }
}
fn mark(i: u64, price: f64) -> SettlementMark {
    SettlementMark { contract: contract(1, Payoff::Linear), source_id: "s".into(), sequence: i, effective_unix_ms: i * D, available_unix_ms: i * D, price }
}
fn events(mid: f64, end: f64) -> [MarginEvent; 2] {
    [MarginEvent { mark: mark(1, mid), due_unix_ms: D }, MarginEvent { mark: mark(2, end), due_unix_ms: 2 * D }]
}
fn terms(cash: f64, r: f64, lag: u64) -> LiquidityTerms {
    let borrowing =
        FinancingCurve::new("curve", asset("USD"), 0, RateConvention::Continuous, vec![RateNode { maturity_unix_ms: 4 * D, annual_rate: r }]).expect("curve");
    LiquidityTerms {
        opening_cash: Money::new(cash, asset("USD")).expect("cash"),
        credit_limit: Money::new(110.0, asset("USD")).expect("limit"),
        borrowing,
        receipt_delay_ms: lag,
        horizon_unix_ms: 4 * D,
    }
}
fn run(t: &CarryTrade, e: &[MarginEvent], l: &LiquidityTerms) -> Result<CarryReplay, CryptoError> {
    replay_carry(t, "s", &mark(0, 105.0), e, 2 * D, l)
}
fn near(x: &Money, y: f64) {
    assert_abs_diff_eq!(x.amount(), y, epsilon = 1e-9);
}

#[test]
fn reconcile_four_charges_and_nonconvergence() {
    let r = run(&trade(91.0, 100.0), &events(125.0, 90.0), &terms(0.0, 0.0, 0)).expect("carry");
    assert_eq!(r.inventory.currency(), &asset("BTC"));
    near(&r.inventory, 1.0);
    near(&r.spot_pnl, -9.0);
    near(&r.margin.net_native, 15.0);
    near(&r.endpoint_hedge_pnl, 15.0);
    near(&r.gross_pnl, 6.0);
    near(&r.total_costs, 3.86);
    near(&r.cash.steps[0].debit, 102.05);
    near(&r.cash.steps[2].receipt, 126.0);
    near(&r.cash.peak_credit, 123.86);
    near(&r.net_pnl, 2.14);
    near(&r.cash.closing_balance, 2.14);
    near(&r.hedge_residual, 0.0);
    near(&r.cash_residual, 0.0);
}

#[test]
fn compare_independent_integer_paths() {
    for mid in [75, 100, 105, 115, 150] {
        for end in [85, 105, 120] {
            for sale in [90, 105, 125] {
                for start in [0, 50, 150] {
                    for lag in 0..=2 {
                        for q in [1, 3] {
                            let mut t = trade(f64::from(sale), 0.0);
                            t.short_contracts = f64::from(2 * q);
                            let e = events(f64::from(mid), f64::from(end));
                            let r = run(&t, &e, &terms(f64::from(start), 0.0, lag * D)).expect("path");
                            let mut cash = start - 100 * q;
                            let mut peak = (-cash).max(0);
                            for day in 1..=4 {
                                let flows = [(1, (105 - mid) * q), (2, (mid - end) * q)];
                                for (due, x) in flows {
                                    if x < 0 && due == day {
                                        cash += x;
                                    }
                                }
                                peak = peak.max(-cash);
                                if day == 2 {
                                    cash += sale * q;
                                }
                                for (due, x) in flows {
                                    if x > 0 && due + lag == day {
                                        cash += x;
                                    }
                                }
                                if day == 2 {
                                    near(&r.cash.balance_at_cutoff, f64::from(cash));
                                }
                            }
                            near(&r.cash.closing_balance, f64::from(cash));
                            near(&r.net_pnl, f64::from(q * (5 + sale - end)));
                            near(&r.cash.peak_credit, f64::from(peak));
                            near(&r.cash.peak_shortfall, f64::from((peak - 110).max(0)));
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn matches_dated_report_when_assumptions_coincide() {
    let t = trade(90.0, 10.0);
    let r = run(&t, &events(105.0, 90.0), &terms(0.0, 0.365, 0)).expect("path");
    let f = CarryFactors::new(pair("USD"), 0, 2 * D, 1.0, (-0.002_f64).exp()).expect("factors");
    let old = CashAndCarry::new(t.spot_entry, t.contract, 105.0, 0, 1.0).expect("trade").dated_report(&f, t.costs, 90.0).expect("dated");
    near(&r.net_pnl, old.net_pnl.amount());
    near(&r.cash.total_interest, old.financing_cost.amount());
}

#[test]
fn path_changes_funding_and_gap_not_gross() {
    let t = trade(90.0, 0.0);
    let l = terms(0.0, 0.365, D);
    let a = run(&t, &events(105.0, 90.0), &l).expect("base");
    let b = run(&t, &events(125.0, 90.0), &l).expect("stress");
    let growth = 0.001_f64.exp();
    let debt = (100.0 * growth + 20.0) * growth - 90.0;
    near(&b.cash.balance_at_cutoff, -debt);
    near(&b.net_pnl, 35.0 - debt * growth);
    assert_eq!(a.gross_pnl, b.gross_pnl);
    assert!(a.net_pnl.amount() > b.net_pnl.amount());
    assert_eq!(a.cash.first_gap_check_unix_ms, None);
    assert_eq!(b.cash.first_gap_check_unix_ms, Some(D));
}

#[test]
fn separate_sale_and_later_hedge_charge() {
    let mut e = events(105.0, 90.0);
    e[1].due_unix_ms = 3 * D;
    let r = run(&trade(90.0, 100.0), &e, &terms(200.0, 0.365, D)).expect("late payment");
    near(&r.cash.balance_at_cutoff, 187.05);
    near(&r.cash.steps[3].debit, 0.90);
    near(&r.cash.steps[4].receipt, 15.0);
    near(&r.cash.total_interest, 0.0);
    near(&r.net_pnl, 1.15);
}

#[test]
fn opening_cash_excluded_and_credit_gap_retained() {
    let t = trade(90.0, 0.0);
    let e = events(105.0, 90.0);
    let mut l = terms(10.0, 0.0, 0);
    l.credit_limit = Money::new(80.0, asset("USD")).expect("limit");
    let r = run(&t, &e, &l).expect("gap");
    near(&r.cash.closing_balance, 15.0);
    near(&r.net_pnl, 5.0);
    near(&r.cash.peak_shortfall, 10.0);
    assert_eq!(r.cash.first_gap_check_unix_ms, Some(0));
    assert_eq!(r, run(&t, &e, &l).expect("repeat"));
}

#[test]
fn reject_wrong_pair_or_cash_unit() {
    let e = events(105.0, 90.0);
    for code in ["USDC", "USDT", "EUR"] {
        let mut t = trade(90.0, 0.0);
        let mut l = terms(0.0, 0.0, 0);
        t.spot_exit = SpotQuote::new(pair(code), 90.0, 2 * D).expect("quote");
        assert!(run(&t, &e, &l).is_err());
        l.opening_cash = Money::new(0.0, asset(code)).expect("cash");
        assert!(run(&trade(90.0, 0.0), &e, &l).is_err());
    }
}

#[test]
fn reject_invalid_hedges() {
    let e = events(105.0, 90.0);
    let l = terms(0.0, 0.0, 0);
    let mut t = trade(90.0, 0.0);
    for n in [0.0, -1.0, f64::NAN, f64::MAX] {
        t.short_contracts = n;
        assert!(run(&t, &e, &l).is_err());
    }
    t.short_contracts = 2.0;
    for c in [
        contract(2, Payoff::Linear),
        contract(1, Payoff::Inverse),
        ContractSpec::new("p", 1, pair("USD"), ContractKind::Perpetual, Payoff::Linear, 1.0).expect("perp"),
    ] {
        t.contract = c;
        assert!(run(&t, &e, &l).is_err());
    }
}

#[test]
fn reject_lookahead_stale_spot_and_incomplete_history() {
    let t = trade(90.0, 0.0);
    let e = events(105.0, 90.0);
    let l = terms(0.0, 0.0, 0);
    let mut base = mark(0, 105.0);
    base.available_unix_ms = 1;
    assert!(replay_carry(&t, "s", &base, &e, 2 * D, &l).is_err());
    assert!(replay_carry(&t, "s", &mark(0, 105.0), &e, D, &l).is_err());
    assert!(replay_carry(&t, "other", &mark(0, 105.0), &e, 2 * D, &l).is_err());
    assert!(run(&t, &e[..1], &l).is_err());
    assert!(run(&CarryTrade { spot_entry: spot(100.0, 1), ..t.clone() }, &e, &l).is_err());
    assert!(run(&CarryTrade { spot_exit: spot(90.0, D), ..t }, &e, &l).is_err());
}

#[test]
fn reject_unreconciled_or_truncated_ledger() {
    let t = trade(90.0, 0.0);
    let e = events(105.0, 90.0);
    assert!(run(&t, &e, &terms(1e25, 0.0, 0)).is_err());
    assert!(run(&t, &e, &terms(0.0, 0.0, 3 * D)).is_err());
}
