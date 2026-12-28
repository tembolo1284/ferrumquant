use fq_crypto::*;
#[path = "support/anchor_curves.rs"]
mod support;

fn position(snapshot: &ForwardCalibration, expiry: u64) -> OptionPosition {
    OptionPosition::new(support::option(snapshot, expiry, OptionSettlement::Base), 0.6, 2.0).expect("position")
}

#[test]
fn constructor_rejects_invalid_names_multipliers_and_nonfinite_shifts() {
    for name in ["", "two words", "line\n", &"x".repeat(129)] {
        assert!(InputScenario::new(name, 1.0, vec![1.0], vec![0.0], 0.0).is_err());
    }
    for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(InputScenario::new("bad", bad, vec![1.0], vec![0.0], 0.0).is_err());
        assert!(InputScenario::new("bad", 1.0, vec![bad], vec![0.0], 0.0).is_err());
    }
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(InputScenario::new("bad", 1.0, vec![1.0], vec![bad], 0.0).is_err());
        assert!(InputScenario::new("bad", 1.0, vec![1.0], vec![0.0], bad).is_err());
    }
}

#[test]
fn vector_dimensions_are_checked_even_for_an_empty_book() {
    let snapshot = support::market("BTC", "USD", 100.0, RateConvention::Continuous);
    for (forwards, rates) in [(vec![], vec![0.0; 3]), (vec![1.0; 3], vec![0.0; 3]), (vec![1.0; 2], vec![]), (vec![1.0; 2], vec![0.0; 4])] {
        let scenario = InputScenario::new("dimension", 1.0, forwards, rates, 0.0).expect("scenario");
        assert!(run_input_scenarios(&snapshot, &[], &[scenario]).is_err());
    }
}

#[test]
fn negative_volatility_and_invalid_simple_accumulation_fail_the_whole_report() {
    let snapshot = support::market("BTC", "USD", 100.0, RateConvention::Simple);
    let positions = [position(&snapshot, snapshot.markets.quotes()[0].expiry_unix_ms)];
    for scenario in [
        InputScenario::new("negative_vol", 1.0, vec![1.0; 2], vec![0.0; 3], -0.7).expect("scenario"),
        InputScenario::new("bad_rate", 1.0, vec![1.0; 2], vec![-5.0; 3], 0.0).expect("scenario"),
    ] {
        assert!(run_input_scenarios(&snapshot, &positions, &[scenario]).is_err());
    }
    let allowed = InputScenario::new("negative_rate_zero_vol", 1.0, vec![1.0; 2], vec![-0.1; 3], -0.6).expect("scenario");
    assert!(run_input_scenarios(&snapshot, &positions, &[allowed]).is_ok());
}

#[test]
fn modified_public_calibration_is_rejected_without_scenarios_or_positions() {
    let original = support::market("BTC", "USD", 100.0, RateConvention::Continuous);
    let mut version = original.clone();
    version.model_version += 1;
    let mut derived = original.clone();
    derived.lines[0].quote_discount += 0.001;
    let mut missing = original.clone();
    missing.lines.pop();
    for altered in [version, derived, missing] {
        assert!(run_input_scenarios(&altered, &[], &[]).is_err());
    }
}

#[test]
fn different_pairs_and_maturities_outside_the_strip_are_rejected() {
    let snapshot = support::market("BTC", "USD", 100.0, RateConvention::Continuous);
    for other in [support::market("BTC", "USDC", 100.0, RateConvention::Continuous), support::market("ETH", "USD", 100.0, RateConvention::Continuous)] {
        let positions = [position(&other, other.markets.quotes()[0].expiry_unix_ms)];
        assert!(run_input_scenarios(&snapshot, &positions, &[]).is_err());
    }
    for expiry in [snapshot.window.as_of_unix_ms() - 1, snapshot.window.as_of_unix_ms(), snapshot.markets.quotes()[1].expiry_unix_ms + 1] {
        assert!(run_input_scenarios(&snapshot, &[position(&snapshot, expiry)], &[]).is_err());
    }
}

#[test]
fn duplicate_names_and_late_failure_leave_original_inputs_unchanged() {
    let snapshot = support::market("BTC", "USD", 100.0, RateConvention::Continuous);
    let original = snapshot.clone();
    let positions = [position(&snapshot, snapshot.markets.quotes()[0].expiry_unix_ms)];
    let before = positions.clone();
    let valid = InputScenario::new("valid", 1.1, vec![1.2; 2], vec![0.01; 3], 0.1).expect("scenario");
    assert!(run_input_scenarios(&snapshot, &positions, &[valid.clone(), valid.clone()]).is_err());
    let invalid = InputScenario::new("invalid", 1.0, vec![1.0; 2], vec![0.0; 3], -1.0).expect("scenario");
    assert!(run_input_scenarios(&snapshot, &positions, &[valid, invalid]).is_err());
    assert_eq!(snapshot, original);
    assert_eq!(positions, before);
}

#[test]
fn overflow_and_rounded_away_requests_do_not_produce_a_report() {
    let snapshot = support::market("BTC", "USD", 100.0, RateConvention::Continuous);
    let positions = [position(&snapshot, snapshot.markets.quotes()[0].expiry_unix_ms)];
    for scenario in [
        InputScenario::new("overflow_spot", f64::MAX, vec![1.0; 2], vec![0.0; 3], 0.0).expect("scenario"),
        InputScenario::new("overflow_curve", 1.0, vec![1.0; 2], vec![f64::MAX; 3], 0.0).expect("scenario"),
        InputScenario::new("tiny_rate", 1.0, vec![1.0; 2], vec![f64::MIN_POSITIVE; 3], 0.0).expect("scenario"),
        InputScenario::new("tiny_vol", 1.0, vec![1.0; 2], vec![0.0; 3], f64::MIN_POSITIVE).expect("scenario"),
    ] {
        assert!(run_input_scenarios(&snapshot, &positions, &[scenario]).is_err());
    }
    let tiny = support::market("BTC", "USD", f64::from_bits(100), RateConvention::Continuous);
    let scenario = InputScenario::new("tiny_price", 1.0 + f64::EPSILON, vec![1.0; 2], vec![0.0; 3], 0.0).expect("scenario");
    assert!(run_input_scenarios(&tiny, &[], &[scenario]).is_err());
}

#[test]
fn portfolio_sum_overflow_is_rejected() {
    let snapshot = support::market("BTC", "USD", 100.0, RateConvention::Continuous);
    let option = support::option(&snapshot, snapshot.markets.quotes()[0].expiry_unix_ms, OptionSettlement::Quote);
    let huge = OptionPosition::new(option, 0.0, 1e307).expect("position");
    assert!(run_input_scenarios(&snapshot, std::slice::from_ref(&huge), &[]).is_ok());
    assert!(run_input_scenarios(&snapshot, &vec![huge; 10], &[]).is_err());
}
