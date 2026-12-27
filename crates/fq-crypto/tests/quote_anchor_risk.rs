use approx::assert_abs_diff_eq;
use fq_crypto::*;
#[path = "support/anchor_curves.rs"]
mod support;

#[test]
fn provenance_node_order_and_repeatability_are_preserved() {
    let snapshot = support::market("BTC", "USD", 100.0, RateConvention::Continuous);
    let option = support::option(&snapshot, snapshot.markets.quotes()[0].expiry_unix_ms, OptionSettlement::Base);
    let before = snapshot.clone();
    let risk = quote_anchor_risk(&snapshot, &option, 0.6, 2.0, 1e-4).expect("risk");
    assert_eq!(snapshot, before);
    assert_eq!(risk, quote_anchor_risk(&snapshot, &option, 0.6, 2.0, 1e-4).expect("repeat"));
    assert_eq!(risk.calibration, snapshot);
    assert_eq!(risk.option, option);
    assert_eq!(risk.model_version, 1);
    for (index, row) in risk.buckets.iter().enumerate() {
        assert_eq!(row.node_index, index);
        assert_eq!(row.node, snapshot.quote_anchor.nodes()[index]);
        assert!(row.down_rate < row.node.annual_rate && row.up_rate > row.node.annual_rate);
        assert_eq!(row.up.instrument_id, option.instrument_id());
        assert_eq!(row.up.specification_version, option.specification_version());
        assert_eq!(row.up.as_of_unix_ms, snapshot.window.as_of_unix_ms());
    }
    fn shareable<T: Send + Sync>() {}
    shareable::<QuoteAnchorRisk>();
    shareable::<AnchorRateBucket>();
    shareable::<AnchorRateScenario>();
}

#[test]
fn spot_forwards_and_iv_stay_fixed_in_both_curve_conventions() {
    for convention in [RateConvention::Simple, RateConvention::Continuous] {
        let snapshot = support::market("BTC", "USD", 100.0, convention);
        let option = support::option(&snapshot, snapshot.markets.quotes()[0].expiry_unix_ms, OptionSettlement::Base);
        let risk = quote_anchor_risk(&snapshot, &option, 0.6, 2.0, 1e-4).expect("risk");
        assert_eq!(risk.calibration.quote_anchor.convention(), convention);
        for value in [&risk.parallel_down.valuation, &risk.parallel_up.valuation] {
            assert_abs_diff_eq!(value.forward, risk.base.forward, epsilon = 1e-10);
            assert_abs_diff_eq!(value.volatility, risk.base.volatility, epsilon = 0.0);
            assert_eq!(value.expiry_unix_ms, option.expiry_unix_ms());
        }
        assert!(risk.parallel_up.valuation.quote_value.amount() < risk.base.quote_value.amount());
        assert!(risk.parallel_down.valuation.quote_value.amount() > risk.base.quote_value.amount());
        for (original, changed) in snapshot.quote_anchor.nodes().iter().zip(&risk.parallel_up.nodes) {
            assert_eq!(original.maturity_unix_ms, changed.maturity_unix_ms);
            assert_abs_diff_eq!(changed.annual_rate - original.annual_rate, 1e-4, epsilon = 1e-16);
        }
    }
}

#[test]
fn native_pv01_keeps_each_currency_and_fixed_spot_conversion() {
    for (base, quote, spot) in [("BTC", "USD", 60_000.0), ("ETH", "USDC", 3_000.0), ("SOL", "EUR", 100.0)] {
        let snapshot = support::market(base, quote, spot, RateConvention::Continuous);
        let option = support::option(&snapshot, snapshot.markets.quotes()[0].expiry_unix_ms, OptionSettlement::Base);
        let risk = quote_anchor_risk(&snapshot, &option, 0.6, 2.0, 1e-4).expect("risk");
        let row = &risk.buckets[0];
        assert_eq!(row.quote_pv01.currency().code(), quote);
        assert_eq!(row.settlement_pv01.currency().code(), base);
        assert_abs_diff_eq!(row.quote_pv01.amount(), row.quote_delta * 1e-4, epsilon = 0.0);
        assert_abs_diff_eq!(row.settlement_delta, row.quote_delta / spot, epsilon = 1e-8);
        assert_abs_diff_eq!(row.settlement_pv01.amount(), row.quote_pv01.amount() / spot, epsilon = 1e-10);
    }
}

#[test]
fn signed_quantities_scale_buckets_and_zero_positions_are_zero() {
    let snapshot = support::market("BTC", "USD", 100.0, RateConvention::Continuous);
    let option = support::option(&snapshot, snapshot.markets.quotes()[0].expiry_unix_ms, OptionSettlement::Quote);
    let long = quote_anchor_risk(&snapshot, &option, 0.6, 2.0, 1e-4).expect("long");
    let short = quote_anchor_risk(&snapshot, &option, 0.6, -4.0, 1e-4).expect("short");
    let flat = quote_anchor_risk(&snapshot, &option, 0.6, 0.0, 1e-4).expect("flat");
    assert!(long.buckets[0].quote_pv01.amount() < 0.0);
    for ((a, b), zero) in long.buckets.iter().zip(&short.buckets).zip(&flat.buckets) {
        assert_abs_diff_eq!(b.quote_delta, -2.0 * a.quote_delta, epsilon = 1e-8);
        assert_abs_diff_eq!(b.quote_gamma, -2.0 * a.quote_gamma, epsilon = 1e-5);
        assert_abs_diff_eq!(zero.quote_delta, 0.0, epsilon = 0.0);
        assert_abs_diff_eq!(zero.quote_gamma, 0.0, epsilon = 0.0);
        assert_abs_diff_eq!(zero.settlement_pv01.amount(), 0.0, epsilon = 0.0);
    }
}

#[test]
fn anchor_nodes_beyond_the_forward_samples_have_zero_sensitivity() {
    let snapshot = support::market("BTC", "USD", 100.0, RateConvention::Continuous);
    let option = support::option(&snapshot, snapshot.markets.quotes()[1].expiry_unix_ms, OptionSettlement::Quote);
    let risk = quote_anchor_risk(&snapshot, &option, 0.6, 2.0, 1e-4).expect("risk");
    let unused = &risk.buckets[2];
    assert_abs_diff_eq!(unused.quote_delta, 0.0, epsilon = 0.0);
    assert_abs_diff_eq!(unused.quote_gamma, 0.0, epsilon = 0.0);
    assert_abs_diff_eq!(unused.quote_pv01.amount(), 0.0, epsilon = 0.0);
}
