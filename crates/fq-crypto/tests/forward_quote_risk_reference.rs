use approx::assert_abs_diff_eq;
use fq_crypto::*;
#[path = "support/forward_quotes.rs"]
mod support;

#[test]
fn zero_volatility_itm_call_has_discounted_linear_forward_risk() {
    let snapshot = support::market("BTC", "USD", 100.0);
    let expiry = snapshot.markets.quotes()[0].expiry_unix_ms;
    let option = support::option(&snapshot, expiry, OptionType::Call, OptionSettlement::Quote);
    let risk = forward_quote_risk(&snapshot, &option, 0.0, 8.0, 1e-4).expect("risk");
    let df = (-0.04_f64 * 0.25).exp();
    assert_abs_diff_eq!(risk.base.quote_value.amount(), 2.0 * df * (110.0 - 100.0), epsilon = 1e-11);
    assert_abs_diff_eq!(risk.factors[1].quote_delta, 2.0 * df, epsilon = 1e-9);
    assert_abs_diff_eq!(risk.factors[1].quote_gamma, 0.0, epsilon = 1e-7);
}

#[test]
fn interpolation_has_chain_rule_delta_and_own_bucket_gamma() {
    let snapshot = support::market("BTC", "USD", 100.0);
    let first = snapshot.markets.quotes()[0].expiry_unix_ms;
    let last = snapshot.markets.quotes()[1].expiry_unix_ms;
    let option = support::option(&snapshot, first + (last - first) / 2, OptionType::Call, OptionSettlement::Quote);
    let risk = forward_quote_risk(&snapshot, &option, 0.0, 8.0, 1e-4).expect("risk");
    let forward = (110.0_f64 * 121.0).sqrt();
    let scale = 2.0 * (-0.04_f64 * 0.375).exp();
    for (row, input) in [(&risk.factors[1], 110.0), (&risk.factors[2], 121.0)] {
        assert_abs_diff_eq!(row.quote_delta, scale * 0.5 * forward / input, epsilon = 1e-7);
        assert_abs_diff_eq!(row.quote_gamma, -scale * 0.25 * forward / (input * input), epsilon = 1e-7);
        assert!(row.quote_gamma < 0.0);
    }
}

#[test]
fn native_spot_risk_differentiates_the_quotient_at_fixed_forward_prices() {
    let snapshot = support::market("BTC", "USD", 100.0);
    let option = support::option(&snapshot, snapshot.markets.quotes()[0].expiry_unix_ms, OptionType::Call, OptionSettlement::Base);
    let risk = forward_quote_risk(&snapshot, &option, 0.0, 8.0, 1e-4).expect("risk");
    let pv = 2.0 * (-0.04_f64 * 0.25).exp() * 10.0;
    assert_abs_diff_eq!(risk.factors[0].quote_delta, 0.0, epsilon = 1e-8);
    assert_abs_diff_eq!(risk.factors[0].settlement_delta, -pv / 100.0_f64.powi(2), epsilon = 1e-9);
    assert_abs_diff_eq!(risk.factors[0].settlement_gamma, 2.0 * pv / 100.0_f64.powi(3), epsilon = 1e-9);
}

#[test]
fn call_put_risk_parity_uses_the_discounted_forward_payoff() {
    let snapshot = support::market("BTC", "USD", 100.0);
    let expiry = snapshot.markets.quotes()[0].expiry_unix_ms;
    let call = support::option(&snapshot, expiry, OptionType::Call, OptionSettlement::Quote);
    let put = support::option(&snapshot, expiry, OptionType::Put, OptionSettlement::Quote);
    let c = forward_quote_risk(&snapshot, &call, 0.6, 8.0, 1e-4).expect("call");
    let p = forward_quote_risk(&snapshot, &put, 0.6, 8.0, 1e-4).expect("put");
    assert_abs_diff_eq!(c.factors[1].quote_delta - p.factors[1].quote_delta, 2.0 * (-0.01_f64).exp(), epsilon = 1e-7);
    assert_abs_diff_eq!(c.factors[1].quote_gamma - p.factors[1].quote_gamma, 0.0, epsilon = 1e-7);
}
