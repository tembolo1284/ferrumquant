use OptionSettlement::{Base, Quote};
use OptionType::{Call, Put};
use approx::assert_abs_diff_eq;
use fq_crypto::*;

const T: u64 = 1_800_000_000_000;
const NOW: u64 = T + 7;
const DUE: u64 = NOW + 31_536_000_000;
const SRC: &str = "paper:index";

fn pair(q: &str) -> AssetPair {
    AssetPair::new(Asset::new("BTC").expect("base"), Asset::new(q).expect("quote")).expect("pair")
}
fn contract(q: &str, kind: OptionType, style: OptionSettlement) -> EuropeanOption {
    EuropeanOption::new("paper:opt", 2, pair(q), kind, 100.0, T, 0.5).expect("option").with_settlement(style)
}
fn evidence(o: &EuropeanOption, price: f64) -> ExpiryFixing {
    ExpiryFixing { option: o.clone(), source_id: SRC.into(), effective_unix_ms: T, available_unix_ms: NOW, price }
}
fn pos(o: &EuropeanOption, n: f64) -> SurfacePosition {
    SurfacePosition::new(o.clone(), n).expect("position")
}
fn curve(ccy: &str, now: u64, end: u64) -> FinancingCurve {
    FinancingCurve::new("paper:df", Asset::new(ccy).expect("ccy"), now, RateConvention::Simple, vec![RateNode { maturity_unix_ms: end, annual_rate: 0.25 }])
        .expect("curve")
}
fn base_flow() -> OptionCashflow {
    let o = contract("USD", Call, Base);
    OptionCashflow::new(&pos(&o, 2.0), SRC, DUE, &evidence(&o, 125.0), NOW).expect("flow")
}

#[test]
fn exact_contract_required_even_when_flat() {
    let o = contract("USD", Call, Base);
    let p = pos(&o, 0.0);
    let other = |id: &str, v, k, t, m| EuropeanOption::new(id, v, pair("USD"), Call, k, t, m).expect("other").with_settlement(Base);
    for bad in [
        other("else", 2, 100.0, T, 0.5),
        other("paper:opt", 3, 100.0, T, 0.5),
        other("paper:opt", 2, 101.0, T, 0.5),
        other("paper:opt", 2, 100.0, T + 1, 0.5),
        other("paper:opt", 2, 100.0, T, 1.0),
        contract("USD", Put, Base),
        contract("USD", Call, Quote),
        contract("USDC", Call, Base),
        contract("USDT", Call, Base),
        contract("EUR", Call, Base),
    ] {
        assert!(OptionCashflow::new(&p, SRC, DUE, &evidence(&bad, 125.0), NOW).is_err());
    }
}

#[test]
fn source_must_be_valid_and_exact() {
    let o = contract("USD", Call, Base);
    let mut f = evidence(&o, 125.0);
    let p = pos(&o, 1.0);
    assert!(OptionCashflow::new(&p, "paper:Index", DUE, &f, NOW).is_err());
    for bad in ["", "a b", "a\n", &"x".repeat(257)] {
        f.source_id = bad.into();
        assert!(OptionCashflow::new(&p, bad, DUE, &f, NOW).is_err());
    }
}

#[test]
fn effective_and_available_are_separate() {
    let o = contract("USD", Call, Quote);
    let p = pos(&o, 1.0);
    let f = evidence(&o, 125.0);
    for now in [T - 1, T, NOW - 1] {
        assert!(OptionCashflow::new(&p, SRC, DUE, &f, now).is_err());
    }
    for bad in [
        ExpiryFixing { effective_unix_ms: T - 1, ..f.clone() },
        ExpiryFixing { effective_unix_ms: T + 1, ..f.clone() },
        ExpiryFixing { available_unix_ms: T - 1, ..f.clone() },
    ] {
        assert!(OptionCashflow::new(&p, SRC, DUE, &bad, NOW).is_err());
    }
    assert!(OptionCashflow::new(&p, SRC, T - 1, &f, NOW).is_err());
    assert!(OptionCashflow::new(&p, SRC, T, &ExpiryFixing { available_unix_ms: T, ..f }, T).is_ok());
}

#[test]
fn late_evidence_preserves_cash_but_no_future_pv() {
    let o = contract("USD", Put, Quote);
    let f = evidence(&o, 80.0);
    for due in [T, NOW] {
        let cf = OptionCashflow::new(&pos(&o, -3.0), SRC, due, &f, NOW).expect("historical");
        assert_eq!(cf.fixing(), &f);
        assert_eq!((cf.as_of_unix_ms(), cf.due_unix_ms()), (NOW, due));
        assert_abs_diff_eq!(cf.signed_contracts(), -3.0);
        assert_abs_diff_eq!(cf.native().amount(), -30.0);
        assert!(cf.future_pv(&curve("USD", NOW, DUE), None).is_err());
    }
}

#[test]
fn signed_economics_and_quote_currency_identity() {
    for q in ["USD", "USDC", "USDT", "EUR"] {
        for style in [Base, Quote] {
            for (kind, price, n, cash) in
                [(Call, 125.0, 2.0, 25.0), (Put, 80.0, -4.0, -40.0), (Call, 90.0, 3.0, 0.0), (Put, 100.0, -1.0, 0.0), (Call, 125.0, 0.0, 0.0)]
            {
                let o = contract(q, kind, style);
                let cf = OptionCashflow::new(&pos(&o, n), SRC, DUE, &evidence(&o, price), NOW).expect("flow");
                assert_eq!(cf.native().currency().code(), if style == Base { "BTC" } else { q });
                assert_eq!(cf.quote_at_fixing().currency().code(), q);
                assert_abs_diff_eq!(cf.quote_at_fixing().amount(), cash, epsilon = 1e-12);
                assert_abs_diff_eq!(cf.native().amount(), if style == Base { cash / price } else { cash }, epsilon = 1e-12);
            }
        }
    }
}

#[test]
fn translation_changes_only_the_reporting_value() {
    let cf = base_flow();
    let df = curve("BTC", NOW, DUE);
    for (s, delta, value) in [(150.0, 4.0, 24.0), (125.0, 0.0, 20.0), (100.0, -4.0, 16.0)] {
        let spot = SpotQuote::new(pair("USD"), s, NOW).expect("spot");
        let pv = cf.future_pv(&df, Some(&spot)).expect("pv");
        assert_eq!(pv, cf.future_pv(&df, Some(&spot)).expect("repeat"));
        assert_eq!(pv.cashflow, cf);
        assert_eq!(pv.native_pv.currency().code(), "BTC");
        assert_eq!(pv.quote_pv.currency().code(), "USD");
        assert_abs_diff_eq!(pv.discount_factor, 0.8, epsilon = 1e-12);
        assert_abs_diff_eq!(pv.native_pv.amount(), 0.16, epsilon = 1e-12);
        assert_abs_diff_eq!(pv.quote_pv_at_fixing_rate.amount(), 20.0, epsilon = 1e-12);
        assert_abs_diff_eq!(pv.retranslation.amount(), delta, epsilon = 1e-12);
        assert_abs_diff_eq!(pv.quote_pv.amount(), value, epsilon = 1e-12);
    }
}

#[test]
fn quote_pv_needs_no_conversion() {
    let o = contract("USDC", Put, Quote);
    let cf = OptionCashflow::new(&pos(&o, -4.0), SRC, DUE, &evidence(&o, 80.0), NOW).expect("flow");
    let df = curve("USDC", NOW, DUE);
    let pv = cf.future_pv(&df, None).expect("pv");
    assert_eq!(pv.native_pv, pv.quote_pv);
    assert_abs_diff_eq!(pv.quote_pv.amount(), -32.0, epsilon = 1e-12);
    assert_abs_diff_eq!(pv.retranslation.amount(), 0.0);
    assert!(cf.future_pv(&curve("USD", NOW, DUE), None).is_err());
    assert!(cf.future_pv(&df, Some(&SpotQuote::new(pair("USDC"), 90.0, NOW).expect("spot"))).is_err());
}

#[test]
fn reject_wrong_or_missing_valuation_inputs() {
    let cf = base_flow();
    let spot = |q: &str, t| SpotQuote::new(pair(q), 150.0, t).expect("spot");
    let df = curve("BTC", NOW, DUE);
    assert!(cf.future_pv(&df, None).is_err());
    for s in [spot("USD", NOW - 1), spot("USD", NOW + 1), spot("EUR", NOW), spot("USDT", NOW)] {
        assert!(cf.future_pv(&df, Some(&s)).is_err());
    }
    for bad in [curve("USD", NOW, DUE), curve("BTC", NOW - 1, DUE), curve("BTC", NOW, DUE - 1)] {
        assert!(cf.future_pv(&bad, Some(&spot("USD", NOW))).is_err());
    }
}

#[test]
fn invalid_prices_and_numeric_overflow_fail() {
    let o = contract("USD", Put, Base);
    let p = pos(&o, 2.0);
    for x in [0.0, -1.0, f64::NAN, f64::INFINITY, f64::MIN_POSITIVE] {
        assert!(OptionCashflow::new(&p, SRC, DUE, &evidence(&o, x), NOW).is_err());
    }
    let cf = OptionCashflow::new(&p, SRC, DUE, &evidence(&o, 10.0), NOW).expect("flow");
    let s = SpotQuote::new(pair("USD"), f64::MAX, NOW).expect("spot");
    assert!(cf.future_pv(&curve("BTC", NOW, DUE), Some(&s)).is_err());
}
