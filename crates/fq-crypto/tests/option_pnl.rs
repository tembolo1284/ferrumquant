use OptionSettlement::{Base, Quote};
use OptionType::{Call, Put};
use PremiumUnit::{PerBaseUnit, PerContract};
use approx::assert_abs_diff_eq;
use fq_crypto::*;

const OPEN: u64 = 1_800_000_000_000;
const T: u64 = OPEN + 100;
const DUE: u64 = T + 10;
const ASOF: u64 = DUE + 5;

fn money(x: f64, c: &str) -> Money {
    Money::new(x, Asset::new(c).expect("asset")).expect("money")
}
fn spot(q: &str, x: f64, t: u64) -> SpotQuote {
    let pair = AssetPair::new(Asset::new("BTC").expect("BTC"), Asset::new(q).expect("quote")).expect("pair");
    SpotQuote::new(pair, x, t).expect("spot")
}
fn case(q: &str, style: OptionSettlement, n: f64, kind: OptionType, price: f64, cutoff: u64) -> (OptionEntry, OptionCashflow, OptionCashEvent) {
    let event = |t, x, fee| OptionCashEvent { effective_unix_ms: t, available_unix_ms: t, fee: money(fee, q), spot: Some(spot(q, x, t)) };
    let option = EuropeanOption::new("test", 1, spot(q, 100.0, OPEN).pair().clone(), kind, 100.0, T, 0.5).expect("option").with_settlement(style);
    let position = SurfacePosition::new(option.clone(), n).expect("position");
    let fix = ExpiryFixing { option, source_id: "idx".into(), effective_unix_ms: T, available_unix_ms: T + 1, price };
    let flow = OptionCashflow::new(&position, "idx", DUE, &fix, cutoff).expect("cashflow");
    (OptionEntry { position, premium: money(2.0, q), unit: PerContract, event: event(OPEN, 100.0, 0.1) }, flow, event(DUE, 150.0, 0.15))
}
fn sample() -> (OptionEntry, OptionCashflow, OptionCashEvent) {
    case("USD", Base, 2.0, Call, 125.0, ASOF)
}
fn near(m: &Money, x: f64) {
    assert_abs_diff_eq!(m.amount(), x, epsilon = 1e-11);
}

#[test]
fn independent_grid_of_512_cash_conventions() {
    let mut count = 0;
    for q in ["USD", "USDC", "USDT", "EUR"] {
        for style in [Base, Quote] {
            for (kind, f, intrinsic) in [(Call, 125.0, 25.0), (Put, 80.0, 20.0)] {
                for n in [-2.0, 2.0] {
                    for mask in 0..16 {
                        let (mut e, cf, mut d) = case(q, style, n, kind, f, ASOF);
                        let factor = if mask & 1 == 0 {
                            1.0
                        } else {
                            e.unit = PerBaseUnit;
                            2.0
                        };
                        let mut held = 0.0;
                        e.premium = if mask & 2 == 0 {
                            money(2.0 * factor, q)
                        } else {
                            held -= 0.02 * n;
                            money(0.02 * factor, "BTC")
                        };
                        if mask & 4 != 0 {
                            held -= 0.001;
                            e.event.fee = money(0.001, "BTC");
                        }
                        if mask & 8 != 0 {
                            d.fee = money(0.001, "BTC");
                        }
                        let r = expiry_pnl(&e, &cf, &d).expect("report");
                        let payoff = n * 0.5 * intrinsic;
                        let paid = if style == Base { payoff * 150.0 / f } else { payoff };
                        let net = paid - 2.0 * n - 0.25;
                        near(&r.gross_quote, paid - 2.0 * n);
                        near(&r.fees_quote, 0.25);
                        near(&r.net_quote_pnl, net);
                        near(&r.fixing_to_due, paid - payoff);
                        near(&r.entry_retranslation, held * 50.0);
                        near(&r.retained_quote_value, net + held * 50.0);
                        near(&r.retained_quote_value, r.net_base_cash.amount() * 150.0 + r.net_quote_cash.amount());
                        assert_eq!(r.net_base_cash.currency().code(), "BTC");
                        assert_eq!(r.net_quote_pnl.currency().code(), q);
                        count += 1;
                    }
                }
            }
        }
    }
    assert_eq!(count, 512);
}

#[test]
fn quote_only_otm_still_pays_fees_and_premium() {
    let (mut e, cf, mut d) = case("EUR", Quote, -3.0, Call, 90.0, DUE);
    e.event.spot = None;
    d.spot = None;
    let r = expiry_pnl(&e, &cf, &d).expect("quote only");
    near(&r.premium_cash, 6.0);
    near(&r.net_quote_cash, 5.75);
    near(&r.net_base_cash, 0.0);
    assert_eq!(r.net_quote_pnl, r.retained_quote_value);
}

#[test]
fn repeatable_at_first_complete_cutoff() {
    let (mut e, cf, mut d) = sample();
    e.event.available_unix_ms = ASOF;
    d.available_unix_ms = ASOF;
    let r = expiry_pnl(&e, &cf, &d).expect("late evidence");
    assert_eq!(r, expiry_pnl(&e, &cf, &d).expect("repeat"));
    assert_eq!((r.entry, r.cashflow, r.payment), (e, cf, d));
}

#[test]
fn no_realization_before_due_or_before_evidence() {
    let (e, cf, d) = sample();
    let (_, early, _) = case("USD", Base, 2.0, Call, 125.0, DUE - 1);
    assert!(expiry_pnl(&e, &early, &d).is_err());
    for t in [OPEN - 1, ASOF + 1] {
        let mut bad = e.clone();
        bad.event.available_unix_ms = t;
        assert!(expiry_pnl(&bad, &cf, &d).is_err());
    }
    for t in [DUE - 1, ASOF + 1] {
        assert!(expiry_pnl(&e, &cf, &OptionCashEvent { available_unix_ms: t, ..d.clone() }).is_err());
    }
}

#[test]
fn event_dates_must_match_lifecycle() {
    let (mut e, cf, mut d) = sample();
    d.effective_unix_ms -= 1;
    d.spot = Some(spot("USD", 150.0, DUE - 1));
    assert!(expiry_pnl(&e, &cf, &d).is_err());
    e.event = OptionCashEvent { effective_unix_ms: T, available_unix_ms: T, fee: money(0.0, "USD"), spot: None };
    assert!(expiry_pnl(&e, &cf, &sample().2).is_err());
}

#[test]
fn reject_changed_quantity_specification_and_flat_entry() {
    let (e, cf, d) = sample();
    for n in [-2.0, 1.0, 2.0 + 1e-12] {
        let (other, _, _) = case("USD", Base, n, Call, 125.0, ASOF);
        assert!(expiry_pnl(&other, &cf, &d).is_err());
    }
    let (_, other, _) = case("USD", Quote, 2.0, Call, 125.0, ASOF);
    assert!(expiry_pnl(&e, &other, &d).is_err());
    let (flat, zero, _) = case("USD", Base, 0.0, Call, 125.0, ASOF);
    assert!(expiry_pnl(&flat, &zero, &d).is_err());
}

#[test]
fn no_fx_fallback_or_cross_currency_substitution() {
    let (mut e, cf, d) = sample();
    e.premium = money(0.02, "BTC");
    for bad in [None, Some(spot("USDC", 100.0, OPEN)), Some(spot("USD", 100.0, OPEN + 1))] {
        e.event.spot = bad;
        assert!(expiry_pnl(&e, &cf, &d).is_err());
    }
    e.event.spot = Some(spot("USD", 100.0, OPEN));
    for bad in [None, Some(spot("USDT", 150.0, DUE)), Some(spot("USD", 150.0, T))] {
        assert!(expiry_pnl(&e, &cf, &OptionCashEvent { spot: bad, ..d.clone() }).is_err());
    }
}

#[test]
fn fees_and_premiums_are_unsigned_and_in_pair() {
    let (e, cf, d) = sample();
    for bad in [money(-1.0, "USD"), money(0.0, "USDC"), money(1.0, "EUR")] {
        let mut x = e.clone();
        x.premium = bad.clone();
        assert!(expiry_pnl(&x, &cf, &d).is_err());
        let mut x = e.clone();
        x.event.fee = bad.clone();
        assert!(expiry_pnl(&x, &cf, &d).is_err());
        assert!(expiry_pnl(&e, &cf, &OptionCashEvent { fee: bad, ..d.clone() }).is_err());
    }
}

#[test]
fn reject_unrepresentable_cash() {
    let (mut e, cf, d) = sample();
    for x in [f64::MAX, f64::MAX / 4.0] {
        e.premium = money(x, "BTC");
        assert!(expiry_pnl(&e, &cf, &d).is_err());
    }
    let (mut tiny, cf, d) = case("USD", Quote, 0.5, Call, 125.0, ASOF);
    tiny.premium = money(f64::from_bits(1), "USD");
    assert!(expiry_pnl(&tiny, &cf, &d).is_err());
}
