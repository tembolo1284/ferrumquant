use fq_crypto::*;
#[path = "support/anchor_curves.rs"]
mod support;

#[test]
fn nonpositive_nonfinite_or_rounded_away_rate_bumps_fail() {
    let snapshot = support::market("BTC", "USD", 100.0, RateConvention::Continuous);
    let option = support::option(&snapshot, snapshot.markets.quotes()[0].expiry_unix_ms, OptionSettlement::Quote);
    for bump in [0.0, -0.01, f64::NAN, f64::INFINITY, 1e-300, f64::MAX] {
        assert!(quote_anchor_risk(&snapshot, &option, 0.6, 1.0, bump).is_err());
    }
}

#[test]
fn edited_derived_fields_versions_and_clock_policies_fail() {
    let snapshot = support::market("BTC", "USD", 100.0, RateConvention::Continuous);
    let option = support::option(&snapshot, snapshot.markets.quotes()[0].expiry_unix_ms, OptionSettlement::Quote);
    let mut version = snapshot.clone();
    version.model_version += 1;
    let mut derived = snapshot.clone();
    derived.lines[0].quote_discount += 0.01;
    let mut absent = snapshot.clone();
    absent.lines.clear();
    let mut clock = snapshot.clone();
    clock.window = QuoteWindow::new(snapshot.window.as_of_unix_ms() + 1, 0, 0);
    for altered in [version, derived, absent, clock] {
        assert!(quote_anchor_risk(&altered, &option, 0.6, 1.0, 1e-4).is_err());
    }
}

#[test]
fn pair_and_maturity_mismatches_do_not_trigger_conversion_or_extrapolation() {
    let snapshot = support::market("BTC", "USD", 100.0, RateConvention::Continuous);
    let other = support::market("BTC", "USDC", 100.0, RateConvention::Continuous);
    let expiry = snapshot.markets.quotes()[0].expiry_unix_ms;
    let wrong = support::option(&other, expiry, OptionSettlement::Quote);
    assert!(quote_anchor_risk(&snapshot, &wrong, 0.6, 1.0, 1e-4).is_err());
    for outside in [expiry - 1, snapshot.markets.quotes()[1].expiry_unix_ms + 1] {
        let option = support::option(&snapshot, outside, OptionSettlement::Quote);
        assert!(quote_anchor_risk(&snapshot, &option, 0.6, 1.0, 1e-4).is_err());
    }
}

#[test]
fn simple_accumulation_boundary_has_no_one_sided_fallback() {
    let original = support::market("BTC", "USD", 100.0, RateConvention::Simple);
    let mut nodes = original.quote_anchor.nodes().to_vec();
    nodes[0].annual_rate = -3.9;
    let curve =
        FinancingCurve::new("negative:anchor", original.quote_anchor.currency().clone(), original.window.as_of_unix_ms(), RateConvention::Simple, nodes)
            .expect("curve");
    let quotes: Vec<_> = original.lines.iter().map(|line| line.observation.clone()).collect();
    let snapshot = fit_forward_snapshot("negative", original.window, original.spot_observation.clone(), &quotes, &curve).expect("fit");
    let option = support::option(&snapshot, snapshot.markets.quotes()[0].expiry_unix_ms, OptionSettlement::Quote);
    let before = snapshot.clone();
    assert!(quote_anchor_risk(&snapshot, &option, 0.6, 1.0, 0.2).is_err());
    assert_eq!(snapshot, before);
    assert!(quote_anchor_risk(&snapshot, &option, 0.6, 1.0, 1e-4).is_ok());
}

#[test]
fn invalid_volatility_quantity_and_pv_overflow_fail() {
    let snapshot = support::market("BTC", "USD", 100.0, RateConvention::Continuous);
    let option = support::option(&snapshot, snapshot.markets.quotes()[0].expiry_unix_ms, OptionSettlement::Quote);
    for vol in [-0.1, f64::NAN, f64::INFINITY] {
        assert!(quote_anchor_risk(&snapshot, &option, vol, 1.0, 1e-4).is_err());
    }
    for quantity in [f64::NAN, f64::INFINITY, f64::MAX] {
        assert!(quote_anchor_risk(&snapshot, &option, 0.6, quantity, 1e-4).is_err());
    }
}

#[test]
fn zero_positions_still_require_valid_shifted_curves() {
    let snapshot = support::market("BTC", "USD", 100.0, RateConvention::Continuous);
    let option = support::option(&snapshot, snapshot.markets.quotes()[0].expiry_unix_ms, OptionSettlement::Base);
    assert!(quote_anchor_risk(&snapshot, &option, 0.6, 0.0, 10_000.0).is_err());
}
