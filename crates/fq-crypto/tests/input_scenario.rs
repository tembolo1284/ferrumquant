use approx::assert_abs_diff_eq;
use fq_crypto::*;
#[path = "support/anchor_curves.rs"]
mod support;

fn positions(snapshot: &ForwardCalibration) -> Vec<OptionPosition> {
    snapshot
        .markets
        .quotes()
        .iter()
        .zip([OptionSettlement::Base, OptionSettlement::Quote])
        .map(|(quote, settlement)| OptionPosition::new(support::option(snapshot, quote.expiry_unix_ms, settlement), 0.6, 2.0).expect("position"))
        .collect()
}

#[test]
fn identity_preserves_evidence_positions_and_multi_expiry_values() {
    for convention in [RateConvention::Simple, RateConvention::Continuous] {
        for (base, quote, price) in [("BTC", "USD", 60_000.0), ("ETH", "USDC", 3_000.0), ("SOL", "EUR", 150.0)] {
            let snapshot = support::market(base, quote, price, convention);
            let positions = positions(&snapshot);
            let identity = InputScenario::new("flat", 1.0, vec![1.0; 2], vec![0.0; 3], 0.0).expect("scenario");
            let report = run_input_scenarios(&snapshot, &positions, &[identity]).expect("report");
            assert_eq!(report.model_version, 1);
            assert_eq!(report.calibration, snapshot);
            assert_eq!(report.positions, positions);
            assert_eq!(report.base.as_of_unix_ms, snapshot.window.as_of_unix_ms());
            assert_eq!(report.base.pair, *snapshot.spot_observation.pair());
            assert_eq!(report.scenarios[0].calibration, snapshot);
            assert_eq!(report.scenarios[0].shocked, report.base);
            assert_abs_diff_eq!(report.scenarios[0].quote_pnl.amount(), 0.0, epsilon = 0.0);
            assert!(report.scenarios[0].settlement_pnl.iter().all(|amount| amount.amount() == 0.0));
            assert_eq!(report.base.legs.len(), 2);
            assert_abs_diff_eq!(report.base.quote_value.amount(), report.base.legs.iter().map(|leg| leg.quote_value.amount()).sum::<f64>(), epsilon = 1e-11);
            for (position, leg) in positions.iter().zip(&report.base.legs) {
                assert_eq!(position.option().instrument_id(), leg.instrument_id);
                assert_abs_diff_eq!(position.volatility(), leg.volatility, epsilon = 0.0);
                assert_abs_diff_eq!(position.signed_contracts(), leg.signed_contracts, epsilon = 0.0);
            }
        }
    }
}

#[test]
fn spot_only_moves_native_base_pv_with_observed_forwards_fixed() {
    let snapshot = support::market("BTC", "USD", 100.0, RateConvention::Continuous);
    let report =
        run_input_scenarios(&snapshot, &positions(&snapshot), &[InputScenario::new("spot_up", 1.25, vec![1.0; 2], vec![0.0; 3], 0.0).expect("scenario")])
            .expect("report");
    let result = &report.scenarios[0];
    assert_abs_diff_eq!(result.quote_pnl.amount(), 0.0, epsilon = 1e-11);
    let base_btc = report.base.settlement_values.iter().find(|m| m.currency().code() == "BTC").expect("BTC");
    let new_btc = result.shocked.settlement_values.iter().find(|m| m.currency().code() == "BTC").expect("BTC");
    let pnl_btc = result.settlement_pnl.iter().find(|m| m.currency().code() == "BTC").expect("BTC");
    assert_abs_diff_eq!(new_btc.amount(), base_btc.amount() / 1.25, epsilon = 1e-12);
    assert_abs_diff_eq!(pnl_btc.amount(), new_btc.amount() - base_btc.amount(), epsilon = 1e-12);
    assert_eq!(result.settlement_pnl[1].currency().code(), "USD");
    assert_abs_diff_eq!(result.scenario.spot_multiplier(), 1.25, epsilon = 0.0);
    assert_eq!(result.calibration.lines[0].observation, snapshot.lines[0].observation);
}

#[test]
fn quote_bid_ask_versions_and_timestamps_follow_the_synthetic_inputs() {
    let snapshot = support::market("BTC", "USD", 100.0, RateConvention::Continuous);
    let old = &snapshot.spot_observation;
    let spot = PriceObservation::new(
        old.instrument_id(),
        old.specification_version(),
        old.pair().clone(),
        old.instrument(),
        BidAsk::new(99.0, 101.0).expect("spread"),
        old.source_id(),
        old.times(),
    )
    .expect("spot");
    let dated: Vec<_> = snapshot.lines.iter().map(|line| line.observation.clone()).collect();
    let snapshot = fit_forward_snapshot("spread", snapshot.window, spot, &dated, &snapshot.quote_anchor).expect("fit");
    let scenario = InputScenario::new("joint", 0.9, vec![1.1, 0.95], vec![0.001, -0.002, 0.0], 0.05).expect("scenario");
    let report = run_input_scenarios(&snapshot, &positions(&snapshot), &[scenario]).expect("report");
    let result = &report.scenarios[0];
    let shifted = &result.calibration.spot_observation;
    assert_abs_diff_eq!(shifted.prices().bid(), 99.0 * 0.9, epsilon = 1e-12);
    assert_abs_diff_eq!(shifted.prices().ask(), 101.0 * 0.9, epsilon = 1e-12);
    assert_eq!(shifted.times(), snapshot.spot_observation.times());
    assert_eq!(shifted.source_id(), snapshot.spot_observation.source_id());
    assert_eq!(shifted.specification_version(), snapshot.spot_observation.specification_version());
    for (index, line) in result.calibration.lines.iter().enumerate() {
        let old = &snapshot.lines[index].observation;
        assert_eq!(line.observation.instrument_id(), old.instrument_id());
        assert_eq!(line.observation.times(), old.times());
        assert_eq!(line.observation.instrument(), old.instrument());
        assert_abs_diff_eq!(line.observation.prices().mid(), old.prices().mid() * result.scenario.forward_multipliers()[index], epsilon = 1e-12);
    }
    assert_eq!(result.scenario.quote_rate_shifts(), &[0.001, -0.002, 0.0]);
    assert_abs_diff_eq!(result.scenario.volatility_shift(), 0.05, epsilon = 0.0);
    assert_abs_diff_eq!(result.shocked.legs[0].volatility, 0.65, epsilon = 1e-15);
    assert_eq!(report.calibration, snapshot);
}

#[test]
fn joint_revaluation_includes_the_forward_rate_interaction() {
    let snapshot = support::market("BTC", "USD", 100.0, RateConvention::Continuous);
    let option = support::option(&snapshot, snapshot.markets.quotes()[0].expiry_unix_ms, OptionSettlement::Base);
    let positions = [OptionPosition::new(option, 0.6, 8.0).expect("position")];
    let make = |name, forward, rate| InputScenario::new(name, 1.0, vec![forward, 1.0], vec![rate, 0.0, 0.0], 0.0).expect("scenario");
    let scenarios = [make("forward", 1.2, 0.0), make("rate", 1.0, 0.02), make("joint", 1.2, 0.02)];
    let report = run_input_scenarios(&snapshot, &positions, &scenarios).expect("report");
    let pnl: Vec<_> = report.scenarios.iter().map(|r| r.quote_pnl.amount()).collect();
    assert!((pnl[2] - pnl[0] - pnl[1]).abs() > 0.01);
    let reversed: Vec<_> = scenarios.iter().rev().cloned().collect();
    let repeat = run_input_scenarios(&snapshot, &positions, &reversed).expect("repeat");
    assert_eq!(report.base, repeat.base);
    for (left, right) in report.scenarios.iter().zip(repeat.scenarios.iter().rev()) {
        assert_eq!(left, right);
    }
}

#[test]
fn signed_positions_net_in_quote_and_native_units() {
    let snapshot = support::market("BTC", "USD", 100.0, RateConvention::Simple);
    let option = support::option(&snapshot, snapshot.markets.quotes()[0].expiry_unix_ms, OptionSettlement::Base);
    let positions = [OptionPosition::new(option.clone(), 0.4, 3.0).expect("long"), OptionPosition::new(option, 0.4, -3.0).expect("short")];
    let scenarios = [InputScenario::new("joint", 0.8, vec![1.1, 1.2], vec![0.01; 3], 0.1).expect("scenario")];
    let report = run_input_scenarios(&snapshot, &positions, &scenarios).expect("report");
    assert_abs_diff_eq!(report.base.quote_value.amount(), 0.0, epsilon = 0.0);
    assert_abs_diff_eq!(report.base.settlement_values[0].amount(), 0.0, epsilon = 0.0);
    assert_abs_diff_eq!(report.scenarios[0].quote_pnl.amount(), 0.0, epsilon = 0.0);
    assert_abs_diff_eq!(report.scenarios[0].settlement_pnl[0].amount(), 0.0, epsilon = 0.0);
}

#[test]
fn empty_book_and_no_scenarios_have_explicit_zero_semantics() {
    let snapshot = support::market("BTC", "USD", 100.0, RateConvention::Continuous);
    let report = run_input_scenarios(&snapshot, &[], &[]).expect("empty report");
    assert_abs_diff_eq!(report.base.quote_value.amount(), 0.0, epsilon = 0.0);
    assert_eq!(report.base.quote_value.currency().code(), "USD");
    assert!(report.base.settlement_values.is_empty() && report.base.legs.is_empty() && report.scenarios.is_empty());
    let scenario = InputScenario::new("valid_market", 1.1, vec![0.9; 2], vec![0.01; 3], -1.0).expect("scenario");
    let report = run_input_scenarios(&snapshot, &[], &[scenario]).expect("empty book has no volatility levels");
    assert_abs_diff_eq!(report.scenarios[0].quote_pnl.amount(), 0.0, epsilon = 0.0);
    assert!(report.scenarios[0].settlement_pnl.is_empty());
}
