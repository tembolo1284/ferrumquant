use approx::assert_abs_diff_eq;
use fq_crypto::*;
#[path = "support/anchor_curves.rs"]
mod support;

#[test]
fn zero_volatility_joint_scenario_has_an_independent_discounted_payoff() {
    for convention in [RateConvention::Continuous, RateConvention::Simple] {
        let snapshot = support::market("BTC", "USD", 100.0, convention);
        let expiry = snapshot.markets.quotes()[0].expiry_unix_ms;
        let option = support::option(&snapshot, expiry, OptionSettlement::Base);
        let positions = [OptionPosition::new(option, 0.0, 8.0).expect("position")];
        let scenario = InputScenario::new("joint", 1.3, vec![1.1, 0.9], vec![0.01, -0.01, 0.0], 0.0).expect("scenario");
        let report = run_input_scenarios(&snapshot, &positions, &[scenario]).expect("report");
        let df = |rate: f64| match convention {
            RateConvention::Continuous => (-rate * 0.25).exp(),
            RateConvention::Simple => 1.0 / (1.0 + rate * 0.25),
        };
        let old = 2.0 * (110.0 - 100.0) * df(0.03);
        let new = 2.0 * (110.0 * 1.1 - 100.0) * df(0.04);
        let result = &report.scenarios[0];
        assert_abs_diff_eq!(report.base.quote_value.amount(), old, epsilon = 1e-11);
        assert_abs_diff_eq!(result.shocked.quote_value.amount(), new, epsilon = 1e-11);
        assert_abs_diff_eq!(result.quote_pnl.amount(), new - old, epsilon = 1e-11);
        assert_abs_diff_eq!(result.settlement_pnl[0].amount(), new / 130.0 - old / 100.0, epsilon = 1e-12);
    }
}

#[test]
fn interpolated_joint_inputs_follow_log_forward_and_sampled_log_discount() {
    let snapshot = support::market("BTC", "USD", 100.0, RateConvention::Continuous);
    let quotes = snapshot.markets.quotes();
    let expiry = quotes[0].expiry_unix_ms + (quotes[1].expiry_unix_ms - quotes[0].expiry_unix_ms) / 2;
    let option = support::option(&snapshot, expiry, OptionSettlement::Quote);
    let report = run_input_scenarios(
        &snapshot,
        &[OptionPosition::new(option, 0.0, -8.0).expect("position")],
        &[InputScenario::new("joint", 1.3, vec![1.2, 0.8], vec![0.01, -0.02, 0.0], 0.0).expect("scenario")],
    )
    .expect("report");
    let forward = ((110.0_f64 * 1.2) * (121.0 * 0.8)).sqrt();
    let df = (-0.5_f64 * (0.04 * 0.25 + 0.03 * 0.5)).exp();
    assert_abs_diff_eq!(report.scenarios[0].shocked.quote_value.amount(), -2.0 * (forward - 100.0) * df, epsilon = 1e-11);
}

#[test]
fn joint_scenarios_obey_put_call_parity_with_mixed_settlements() {
    let snapshot = support::market("ETH", "USDC", 100.0, RateConvention::Simple);
    let expiry = snapshot.markets.quotes()[0].expiry_unix_ms;
    let call = support::option(&snapshot, expiry, OptionSettlement::Quote);
    let put = EuropeanOption::new("put", 1, call.pair().clone(), OptionType::Put, call.strike(), expiry, call.base_units_per_contract())
        .expect("put")
        .with_settlement(OptionSettlement::Base);
    let positions = [OptionPosition::new(call, 0.7, 8.0).expect("call"), OptionPosition::new(put, 0.7, -8.0).expect("put")];
    let scenario = InputScenario::new("joint", 0.9, vec![0.9, 1.1], vec![0.02, 0.0, 0.0], 0.1).expect("scenario");
    let report = run_input_scenarios(&snapshot, &positions, &[scenario]).expect("report");
    let result = &report.scenarios[0];
    let expected = 2.0 * (110.0 * 0.9 - 100.0) / (1.0 + 0.05 * 0.25);
    assert_abs_diff_eq!(result.shocked.quote_value.amount(), expected, epsilon = 1e-10);
    assert_abs_diff_eq!(
        result.shocked.settlement_values.iter().map(|m| if m.currency().code() == "ETH" { m.amount() * 90.0 } else { m.amount() }).sum::<f64>(),
        expected,
        epsilon = 1e-10
    );
    assert_abs_diff_eq!(result.shocked.legs[0].volatility, 0.8, epsilon = 1e-15);
}

#[test]
fn each_observed_quote_up_scenario_matches_the_retained_bucket_valuation() {
    let snapshot = support::market("BTC", "USD", 100.0, RateConvention::Continuous);
    let quotes = snapshot.markets.quotes();
    let option = support::option(&snapshot, quotes[0].expiry_unix_ms + (quotes[1].expiry_unix_ms - quotes[0].expiry_unix_ms) / 2, OptionSettlement::Base);
    let risk = forward_quote_risk(&snapshot, &option, 0.6, 2.0, 1e-3).expect("risk");
    let mut scenarios = Vec::new();
    for index in 0..risk.factors.len() {
        let mut forward = vec![1.0; 2];
        if index > 0 {
            forward[index - 1] = 1.001;
        }
        scenarios.push(InputScenario::new(format!("factor_{index}"), if index == 0 { 1.001 } else { 1.0 }, forward, vec![0.0; 3], 0.0).expect("scenario"));
    }
    let report = run_input_scenarios(&snapshot, &[OptionPosition::new(option, 0.6, 2.0).expect("position")], &scenarios).expect("report");
    for (result, factor) in report.scenarios.iter().zip(risk.factors) {
        assert_eq!(result.shocked.legs[0], factor.up);
    }
}

#[test]
fn parallel_rate_scenarios_match_the_anchor_revaluation_in_both_conventions() {
    for convention in [RateConvention::Simple, RateConvention::Continuous] {
        let snapshot = support::market("BTC", "USD", 100.0, convention);
        let option = support::option(&snapshot, snapshot.markets.quotes()[0].expiry_unix_ms, OptionSettlement::Base);
        let risk = quote_anchor_risk(&snapshot, &option, 0.6, 2.0, 1e-4).expect("risk");
        let scenarios: Vec<_> = [1e-4, -1e-4]
            .iter()
            .enumerate()
            .map(|(index, h)| InputScenario::new(format!("rate_{index}"), 1.0, vec![1.0; 2], vec![*h; 3], 0.0).expect("scenario"))
            .collect();
        let report = run_input_scenarios(&snapshot, &[OptionPosition::new(option, 0.6, 2.0).expect("position")], &scenarios).expect("report");
        assert_eq!(report.scenarios[0].shocked.legs[0], risk.parallel_up.valuation);
        assert_eq!(report.scenarios[1].shocked.legs[0], risk.parallel_down.valuation);
    }
}

#[test]
fn native_pnl_conversion_has_a_retranslation_term_when_spot_moves() {
    let snapshot = support::market("BTC", "USD", 100.0, RateConvention::Continuous);
    let option = support::option(&snapshot, snapshot.markets.quotes()[0].expiry_unix_ms, OptionSettlement::Base);
    let report = run_input_scenarios(
        &snapshot,
        &[OptionPosition::new(option, 0.0, 8.0).expect("position")],
        &[InputScenario::new("joint", 1.2, vec![1.1, 1.0], vec![0.0; 3], 0.0).expect("scenario")],
    )
    .expect("report");
    let result = &report.scenarios[0];
    let retranslation = report.base.settlement_values[0].amount() * (120.0 - 100.0);
    assert_abs_diff_eq!(result.quote_pnl.amount(), result.settlement_pnl[0].amount() * 120.0 + retranslation, epsilon = 1e-11);
    assert!((result.quote_pnl.amount() - result.settlement_pnl[0].amount() * 120.0).abs() > 1.0);
}
