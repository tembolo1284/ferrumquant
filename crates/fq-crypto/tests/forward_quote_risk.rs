use approx::assert_abs_diff_eq;
use fq_crypto::*;
#[path = "support/forward_quotes.rs"]
mod support;

#[test]
fn evidence_order_repeatability_and_immutable_inputs() {
    let snapshot = support::market("BTC", "USD", 100.0);
    let expiry = snapshot.lines[0].observation.instrument().expiry_unix_ms().expect("dated");
    let option = support::option(&snapshot, expiry, OptionType::Call, OptionSettlement::Base);
    let before = snapshot.clone();
    let risk = forward_quote_risk(&snapshot, &option, 0.6, 2.0, 1e-4).expect("risk");
    assert_eq!(snapshot, before);
    assert_eq!(risk, forward_quote_risk(&snapshot, &option, 0.6, 2.0, 1e-4).expect("repeat"));
    assert_eq!(risk.calibration, snapshot);
    assert_eq!(risk.option, option);
    assert_eq!(risk.model_version, 1);
    assert_eq!(risk.factors.iter().map(|row| row.observation.instrument_id()).collect::<Vec<_>>(), vec!["spot", "quarter", "half"]);
    assert_eq!(risk.factors[2].observation.instrument(), snapshot.lines[1].observation.instrument());
    for row in &risk.factors {
        assert_eq!(row.observation.specification_version(), 7);
        assert_eq!(row.observation.source_id(), "synthetic:v1");
        assert_eq!(row.observation.times().source_unix_ms, snapshot.window.as_of_unix_ms() - 100);
        assert!(row.down_mid < row.observation.prices().mid() && row.up_mid > row.observation.prices().mid());
    }
}

#[test]
fn direct_forward_bucket_agrees_with_black_forward_greeks() {
    let snapshot = support::market("BTC", "USD", 100.0);
    let expiry = snapshot.markets.quotes()[0].expiry_unix_ms;
    let option = support::option(&snapshot, expiry, OptionType::Call, OptionSettlement::Quote);
    let risk = forward_quote_risk(&snapshot, &option, 0.6, 2.0, 1e-4).expect("risk");
    let row = &risk.factors[1];
    assert_abs_diff_eq!(row.quote_delta, risk.base.quote_forward_greeks.delta, epsilon = 2e-5);
    assert_abs_diff_eq!(row.quote_gamma, risk.base.quote_forward_greeks.gamma, epsilon = 2e-6);
    assert_abs_diff_eq!(row.settlement_delta, row.quote_delta, epsilon = 0.0);
    assert_abs_diff_eq!(row.settlement_gamma, row.quote_gamma, epsilon = 0.0);
}

#[test]
fn unused_dated_input_has_zero_option_sensitivity() {
    let snapshot = support::market("BTC", "USD", 100.0);
    let option = support::option(&snapshot, snapshot.markets.quotes()[0].expiry_unix_ms, OptionType::Put, OptionSettlement::Base);
    let risk = forward_quote_risk(&snapshot, &option, 0.6, 2.0, 1e-4).expect("risk");
    let unused = &risk.factors[2];
    assert_abs_diff_eq!(unused.quote_delta, 0.0, epsilon = 0.0);
    assert_abs_diff_eq!(unused.quote_gamma, 0.0, epsilon = 0.0);
    assert_abs_diff_eq!(unused.settlement_delta, 0.0, epsilon = 0.0);
    assert_abs_diff_eq!(unused.settlement_gamma, 0.0, epsilon = 0.0);
}

#[test]
fn quantities_preserve_sign_scaling_and_zero_risk() {
    let snapshot = support::market("BTC", "USD", 100.0);
    let option = support::option(&snapshot, snapshot.markets.quotes()[0].expiry_unix_ms, OptionType::Call, OptionSettlement::Base);
    let long = forward_quote_risk(&snapshot, &option, 0.6, 2.0, 1e-4).expect("long");
    let short = forward_quote_risk(&snapshot, &option, 0.6, -4.0, 1e-4).expect("short");
    let zero = forward_quote_risk(&snapshot, &option, 0.6, 0.0, 1e-4).expect("zero");
    for ((a, b), flat) in long.factors.iter().zip(&short.factors).zip(&zero.factors) {
        assert_abs_diff_eq!(b.quote_delta, -2.0 * a.quote_delta, epsilon = 1e-9);
        assert_abs_diff_eq!(b.quote_gamma, -2.0 * a.quote_gamma, epsilon = 1e-8);
        assert_abs_diff_eq!(b.settlement_delta, -2.0 * a.settlement_delta, epsilon = 1e-9);
        assert_abs_diff_eq!(flat.quote_delta, 0.0, epsilon = 0.0);
        assert_abs_diff_eq!(flat.quote_gamma, 0.0, epsilon = 0.0);
        assert_abs_diff_eq!(flat.settlement_delta, 0.0, epsilon = 0.0);
    }
}

#[test]
fn buckets_remain_in_their_quote_and_native_currencies() {
    for (base, quote, spot) in [("BTC", "USD", 60_000.0), ("ETH", "USDC", 3_000.0), ("SOL", "EUR", 100.0)] {
        let snapshot = support::market(base, quote, spot);
        let option = support::option(&snapshot, snapshot.markets.quotes()[0].expiry_unix_ms, OptionType::Call, OptionSettlement::Base);
        let risk = forward_quote_risk(&snapshot, &option, 0.6, 2.0, 1e-4).expect("risk");
        assert_eq!(risk.base.quote_value.currency().code(), quote);
        assert_eq!(risk.base.settlement_value.currency().code(), base);
        assert_abs_diff_eq!(risk.factors[1].settlement_delta, risk.factors[1].quote_delta / spot, epsilon = 1e-8);
        assert_eq!(risk.factors[1].up.instrument_id, option.instrument_id());
        assert_eq!(risk.factors[1].up.specification_version, option.specification_version());
    }
}

#[test]
fn quoted_forward_and_frozen_carry_spot_risks_are_different_coordinates() {
    let snapshot = support::market("BTC", "USD", 100.0);
    let option = support::option(&snapshot, snapshot.markets.quotes()[0].expiry_unix_ms, OptionType::Call, OptionSettlement::Base);
    let risk = forward_quote_risk(&snapshot, &option, 0.6, 2.0, 1e-4).expect("risk");
    assert!(risk.base.quote_spot_greeks.delta > 0.0);
    assert_abs_diff_eq!(risk.factors[0].quote_delta, 0.0, epsilon = 1e-8);
    assert!(risk.base.settlement_spot_greeks.delta > 0.0);
    assert!(risk.factors[0].settlement_delta < 0.0);
}
