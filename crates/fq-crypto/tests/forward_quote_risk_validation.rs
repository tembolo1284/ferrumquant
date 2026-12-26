use fq_crypto::*;
#[path = "support/forward_quotes.rs"]
mod support;

#[test]
fn invalid_or_unrepresentable_bump_steps_fail() {
    let snapshot = support::market("BTC", "USD", 100.0);
    let option = support::option(&snapshot, snapshot.markets.quotes()[0].expiry_unix_ms, OptionType::Call, OptionSettlement::Quote);
    for bump in [0.0, -0.01, 1.0, 2.0, f64::NAN, f64::INFINITY, f64::EPSILON / 4.0] {
        assert!(forward_quote_risk(&snapshot, &option, 0.6, 1.0, bump).is_err());
    }
}

#[test]
fn edited_public_calibration_reports_are_not_trusted() {
    let snapshot = support::market("BTC", "USD", 100.0);
    let option = support::option(&snapshot, snapshot.markets.quotes()[0].expiry_unix_ms, OptionType::Call, OptionSettlement::Quote);
    let mut version = snapshot.clone();
    version.model_version += 1;
    let mut derived = snapshot.clone();
    derived.lines[0].implied_base_discount += 0.01;
    let mut residual = snapshot.clone();
    residual.lines[0].midpoint_residual = f64::NAN;
    let mut absent = snapshot.clone();
    absent.lines.clear();
    let mut clock = snapshot.clone();
    clock.window = QuoteWindow::new(snapshot.window.as_of_unix_ms(), 99, 0);
    for altered in [version, derived, residual, absent, clock] {
        assert!(forward_quote_risk(&altered, &option, 0.6, 1.0, 1e-4).is_err());
    }
}

#[test]
fn currencies_and_maturity_coverage_remain_explicit() {
    let snapshot = support::market("BTC", "USD", 100.0);
    let other = support::market("BTC", "USDC", 100.0);
    let expiry = snapshot.markets.quotes()[0].expiry_unix_ms;
    let wrong = support::option(&other, expiry, OptionType::Call, OptionSettlement::Quote);
    assert!(forward_quote_risk(&snapshot, &wrong, 0.6, 1.0, 1e-4).is_err());
    for outside in [expiry - 1, snapshot.markets.quotes()[1].expiry_unix_ms + 1] {
        let option = support::option(&snapshot, outside, OptionType::Call, OptionSettlement::Quote);
        assert!(forward_quote_risk(&snapshot, &option, 0.6, 1.0, 1e-4).is_err());
    }
}

#[test]
fn nonfinite_positions_and_invalid_volatility_fail() {
    let snapshot = support::market("BTC", "USD", 100.0);
    let option = support::option(&snapshot, snapshot.markets.quotes()[0].expiry_unix_ms, OptionType::Call, OptionSettlement::Quote);
    for vol in [-0.1, f64::NAN, f64::INFINITY] {
        assert!(forward_quote_risk(&snapshot, &option, vol, 1.0, 1e-4).is_err());
    }
    for quantity in [f64::NAN, f64::INFINITY, f64::MAX] {
        assert!(forward_quote_risk(&snapshot, &option, 0.6, quantity, 1e-4).is_err());
    }
}

#[test]
fn overflowing_shocked_inputs_fail_even_for_zero_positions() {
    let snapshot = support::market("BTC", "USD", 1e308);
    let option = support::option(&snapshot, snapshot.markets.quotes()[0].expiry_unix_ms, OptionType::Call, OptionSettlement::Quote);
    assert!(forward_quote_risk(&snapshot, &option, 0.6, 0.0, 0.9).is_err());
    fn shareable<T: Send + Sync>() {}
    shareable::<ForwardQuoteRisk>();
    shareable::<ForwardQuoteSensitivity>();
}
