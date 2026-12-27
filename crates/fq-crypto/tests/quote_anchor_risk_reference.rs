use approx::assert_abs_diff_eq;
use fq_crypto::*;
#[path = "support/anchor_curves.rs"]
mod support;

fn replace_anchor(snapshot: &ForwardCalibration, nodes: Vec<RateNode>) -> ForwardCalibration {
    let old = &snapshot.quote_anchor;
    let curve = FinancingCurve::new(old.curve_id(), old.currency().clone(), old.as_of_unix_ms(), old.convention(), nodes).expect("curve");
    let quotes: Vec<_> = snapshot.lines.iter().map(|line| line.observation.clone()).collect();
    fit_forward_snapshot("reference:v1", snapshot.window, snapshot.spot_observation.clone(), &quotes, &curve).expect("fit")
}

#[test]
fn continuous_node_risk_has_the_discounted_payoff_derivatives() {
    let snapshot = support::market("BTC", "USD", 100.0, RateConvention::Continuous);
    let option = support::option(&snapshot, snapshot.markets.quotes()[0].expiry_unix_ms, OptionSettlement::Quote);
    let risk = quote_anchor_risk(&snapshot, &option, 0.0, 8.0, 1e-4).expect("risk");
    let pv = 2.0 * (110.0 - 100.0) * (-0.03_f64 * 0.25).exp();
    assert_abs_diff_eq!(risk.base.quote_value.amount(), pv, epsilon = 1e-11);
    assert_abs_diff_eq!(risk.buckets[0].quote_delta, -0.25 * pv, epsilon = 1e-7);
    assert_abs_diff_eq!(risk.buckets[0].quote_gamma, 0.25_f64.powi(2) * pv, epsilon = 1e-5);
    assert_abs_diff_eq!(risk.buckets[0].quote_pv01.amount(), -0.25 * pv * 1e-4, epsilon = 1e-11);
}

#[test]
fn simple_zero_rates_use_the_simple_accumulation_derivatives() {
    let snapshot = support::market("BTC", "USD", 100.0, RateConvention::Simple);
    let option = support::option(&snapshot, snapshot.markets.quotes()[0].expiry_unix_ms, OptionSettlement::Quote);
    let risk = quote_anchor_risk(&snapshot, &option, 0.0, 8.0, 1e-4).expect("risk");
    let accumulation = 1.0 + 0.03 * 0.25;
    let pv = 20.0 / accumulation;
    let coefficient = 0.25 / accumulation;
    assert_abs_diff_eq!(risk.base.quote_value.amount(), pv, epsilon = 1e-11);
    assert_abs_diff_eq!(risk.buckets[0].quote_delta, -coefficient * pv, epsilon = 1e-7);
    assert_abs_diff_eq!(risk.buckets[0].quote_gamma, 2.0 * coefficient * coefficient * pv, epsilon = 2e-5);
}

#[test]
fn interpolated_continuous_nodes_have_log_discount_weights() {
    let snapshot = support::market("BTC", "USD", 100.0, RateConvention::Continuous);
    let q = snapshot.markets.quotes();
    let option = support::option(&snapshot, q[0].expiry_unix_ms + (q[1].expiry_unix_ms - q[0].expiry_unix_ms) / 2, OptionSettlement::Base);
    let risk = quote_anchor_risk(&snapshot, &option, 0.0, 8.0, 1e-4).expect("risk");
    let df = (-0.5_f64 * (0.03 * 0.25 + 0.05 * 0.5)).exp();
    let pv = 2.0 * ((110.0_f64 * 121.0).sqrt() - 100.0) * df;
    assert_abs_diff_eq!(risk.base.quote_value.amount(), pv, epsilon = 1e-11);
    for (row, time) in risk.buckets[..2].iter().zip([0.25, 0.5]) {
        let coefficient = 0.5 * time;
        assert_abs_diff_eq!(row.quote_delta, -coefficient * pv, epsilon = 1e-7);
        assert_abs_diff_eq!(row.quote_gamma, coefficient * coefficient * pv, epsilon = 2e-5);
        assert_abs_diff_eq!(row.settlement_delta, -coefficient * pv / 100.0, epsilon = 1e-8);
    }
}

#[test]
fn interpolated_simple_nodes_include_curvature_of_log_accumulation() {
    let snapshot = support::market("BTC", "USD", 100.0, RateConvention::Simple);
    let q = snapshot.markets.quotes();
    let option = support::option(&snapshot, q[0].expiry_unix_ms + (q[1].expiry_unix_ms - q[0].expiry_unix_ms) / 2, OptionSettlement::Quote);
    let risk = quote_anchor_risk(&snapshot, &option, 0.0, 8.0, 1e-4).expect("risk");
    let df = 1.0 / ((1.0_f64 + 0.03 * 0.25) * (1.0 + 0.05 * 0.5)).sqrt();
    let pv = 2.0 * ((110.0_f64 * 121.0).sqrt() - 100.0) * df;
    for (row, (rate, time)) in risk.buckets[..2].iter().zip([(0.03, 0.25), (0.05, 0.5)]) {
        let d = time / (1.0 + rate * time);
        assert_abs_diff_eq!(row.quote_delta, -0.5 * d * pv, epsilon = 1e-7);
        assert_abs_diff_eq!(row.quote_gamma, 0.75 * d * d * pv, epsilon = 2e-5);
    }
}

#[test]
fn parallel_revaluation_includes_cross_node_gamma() {
    let snapshot = support::market("BTC", "USD", 100.0, RateConvention::Continuous);
    let q = snapshot.markets.quotes();
    let option = support::option(&snapshot, q[0].expiry_unix_ms + (q[1].expiry_unix_ms - q[0].expiry_unix_ms) / 2, OptionSettlement::Quote);
    let h = 1e-4;
    let risk = quote_anchor_risk(&snapshot, &option, 0.0, 8.0, h).expect("risk");
    let pv = risk.base.quote_value.amount();
    let up = risk.parallel_up.valuation.quote_value.amount();
    let down = risk.parallel_down.valuation.quote_value.amount();
    assert_abs_diff_eq!(up, pv * (-h * 0.375_f64).exp(), epsilon = 1e-11);
    assert_abs_diff_eq!(down, pv * (h * 0.375_f64).exp(), epsilon = 1e-11);
    let parallel_delta = (up - down) / (2.0 * h);
    let parallel_gamma = ((up - pv) + (down - pv)) / (h * h);
    assert_abs_diff_eq!(parallel_delta, risk.buckets.iter().map(|row| row.quote_delta).sum::<f64>(), epsilon = 1e-6);
    assert_abs_diff_eq!(parallel_gamma, 0.375_f64.powi(2) * pv, epsilon = 2e-5);
    assert!(parallel_gamma > risk.buckets.iter().map(|row| row.quote_gamma).sum::<f64>() + 0.1);
}

#[test]
fn anchor_nodes_between_forward_samples_can_be_unused() {
    let snapshot = support::market("BTC", "USD", 100.0, RateConvention::Continuous);
    let mut nodes = snapshot.quote_anchor.nodes().to_vec();
    let middle = nodes[0].maturity_unix_ms + (nodes[1].maturity_unix_ms - nodes[0].maturity_unix_ms) / 2;
    nodes.insert(1, RateNode { maturity_unix_ms: middle, annual_rate: 0.2 });
    let dense = replace_anchor(&snapshot, nodes);
    let option = support::option(&dense, middle, OptionSettlement::Quote);
    let risk = quote_anchor_risk(&dense, &option, 0.6, 2.0, 1e-4).expect("risk");
    let old = snapshot.markets.market(middle).expect("market").value(&option, 0.6, 2.0).expect("value");
    assert_abs_diff_eq!(risk.base.quote_value.amount(), old.quote_value.amount(), epsilon = 1e-12);
    assert_abs_diff_eq!(risk.buckets[1].quote_delta, 0.0, epsilon = 0.0);
    assert_abs_diff_eq!(risk.buckets[1].quote_gamma, 0.0, epsilon = 0.0);
}

#[test]
fn the_implicit_as_of_discount_participates_in_anchor_interpolation() {
    let snapshot = support::market("BTC", "USD", 100.0, RateConvention::Continuous);
    let sparse = replace_anchor(&snapshot, snapshot.quote_anchor.nodes()[1..].to_vec());
    let option = support::option(&sparse, sparse.markets.quotes()[0].expiry_unix_ms, OptionSettlement::Quote);
    let risk = quote_anchor_risk(&sparse, &option, 0.0, 8.0, 1e-4).expect("risk");
    let pv = 20.0 * (-0.05_f64 * 0.25).exp();
    assert_abs_diff_eq!(risk.base.quote_value.amount(), pv, epsilon = 1e-11);
    assert_abs_diff_eq!(risk.buckets[0].quote_delta, -0.25 * pv, epsilon = 1e-7);
    assert_abs_diff_eq!(risk.buckets[0].quote_gamma, 0.25_f64.powi(2) * pv, epsilon = 2e-5);
}
