use approx::assert_abs_diff_eq;
use fq_crypto::*;

const NOW: u64 = 1_797_638_400_000;
const YEAR: u64 = 365 * 86_400_000;
const Q: u64 = NOW + YEAR / 4;

fn pair(quote: &str) -> AssetPair {
    AssetPair::new(Asset::new("BTC").expect("asset"), Asset::new(quote).expect("asset")).expect("pair")
}
fn observation(id: &str, pair: AssetPair, kind: QuoteInstrument, bid: f64, ask: f64) -> PriceObservation {
    PriceObservation::new(
        id,
        1,
        pair,
        kind,
        BidAsk::new(bid, ask).expect("prices"),
        "fixture:v1",
        ObservationTimes { source_unix_ms: NOW - 100, received_unix_ms: NOW },
    )
    .expect("observation")
}
fn spot() -> PriceObservation {
    observation("spot", pair("USD"), QuoteInstrument::Spot, 99.5, 100.5)
}
fn forward(id: &str, expiry: u64) -> PriceObservation {
    observation(id, pair("USD"), QuoteInstrument::Forward { expiry_unix_ms: expiry }, 101.5, 102.5)
}
fn anchor(currency: &str, now: u64, horizon: u64, rate: f64) -> FinancingCurve {
    FinancingCurve::new(
        "fixture:anchor:v1",
        Asset::new(currency).expect("asset"),
        now,
        RateConvention::Continuous,
        vec![RateNode { maturity_unix_ms: horizon, annual_rate: rate }],
    )
    .expect("curve")
}
fn window() -> QuoteWindow {
    QuoteWindow::new(NOW, 500, 500)
}

#[test]
fn anchored_nodes_reproduce_prices_and_implied_carry() {
    let dated = forward("forward:Q", Q);
    let curve = anchor("USD", NOW, Q, 0.05);
    let fit = fit_forward_snapshot("fixture:fit:v1", window(), spot(), std::slice::from_ref(&dated), &curve).expect("fit");
    let line = &fit.lines[0];
    assert_abs_diff_eq!(line.reconstructed_forward, 102.0, epsilon = 1e-12);
    assert_abs_diff_eq!(line.midpoint_residual, 0.0, epsilon = 1e-12);
    assert_abs_diff_eq!(line.annualized_log_carry, 1.02_f64.ln() / 0.25, epsilon = 1e-13);
    assert_abs_diff_eq!(line.implied_base_discount, 1.02 * (-0.0125_f64).exp(), epsilon = 1e-13);
    assert_abs_diff_eq!(line.implied_base_zero_rate, 0.05 - 1.02_f64.ln() / 0.25, epsilon = 1e-13);
    assert!(line.implied_base_zero_rate < 0.0);
    assert!(line.annualized_log_carry_bid < line.annualized_log_carry && line.annualized_log_carry < line.annualized_log_carry_ask);
    assert_eq!(line.observation, dated);
    assert_eq!(fit.quote_anchor, curve);
    assert_eq!(fit.model_version, 1);
    assert_eq!(fit.spot_observation.times().source_unix_ms, NOW - 100);
    assert_eq!(fit.markets.spot().as_of_unix_ms(), NOW);
}

#[test]
fn forwards_alone_do_not_identify_two_separate_financing_curves() {
    let quotes = [forward("forward:Q", Q)];
    let first = fit_forward_snapshot("first", window(), spot(), &quotes, &anchor("USD", NOW, Q, 0.05)).expect("fit");
    let second = fit_forward_snapshot("second", window(), spot(), &quotes, &anchor("USD", NOW, Q, 0.07)).expect("fit");
    assert_abs_diff_eq!(first.lines[0].reconstructed_forward, second.lines[0].reconstructed_forward, epsilon = 1e-12);
    assert_abs_diff_eq!(second.lines[0].implied_base_zero_rate - first.lines[0].implied_base_zero_rate, 0.02, epsilon = 1e-13);
}

#[test]
fn wrong_kinds_pairs_order_and_duplicate_ids_are_rejected() {
    let curve = anchor("USD", NOW, NOW + YEAR, 0.05);
    let wrong_pair = observation("wrong", pair("USDC"), QuoteInstrument::Forward { expiry_unix_ms: Q }, 101.0, 103.0);
    for observations in [
        vec![],
        vec![spot()],
        vec![wrong_pair],
        vec![forward("same", Q), forward("same", Q + 1)],
        vec![forward("a", Q + 1), forward("b", Q)],
        vec![forward("a", Q), forward("b", Q)],
    ] {
        assert!(fit_forward_snapshot("fit", window(), spot(), &observations, &curve).is_err());
    }
    assert!(fit_forward_snapshot("fit", window(), forward("not-spot", Q), &[forward("dated", Q)], &curve).is_err());
    assert!(fit_forward_snapshot("bad id", window(), spot(), &[forward("dated", Q)], &curve).is_err());
    assert!(fit_forward_snapshot("fit", window(), spot(), &[forward("spot", Q)], &curve).is_err());
}

#[test]
fn anchor_currency_clock_and_coverage_are_explicit() {
    for curve in [anchor("USDC", NOW, Q, 0.05), anchor("USD", NOW + 1, Q, 0.05), anchor("USD", NOW, Q - 1, 0.05)] {
        assert!(fit_forward_snapshot("fit", window(), spot(), &[forward("dated", Q)], &curve).is_err());
    }
    assert!(fit_forward_snapshot("fit", QuoteWindow::new(NOW, 99, 500), spot(), &[forward("dated", Q)], &anchor("USD", NOW, Q, 0.05)).is_err());
}

#[test]
fn proxy_labels_repeatability_and_bounded_coverage_are_preserved() {
    let proxy = observation("future:Q", pair("USD"), QuoteInstrument::DatedFutureProxy { expiry_unix_ms: Q }, 101.5, 102.5);
    let inputs = vec![proxy];
    let original = inputs.clone();
    let curve = anchor("USD", NOW, Q, 0.05);
    let fit = fit_forward_snapshot("fit", window(), spot(), &inputs, &curve).expect("fit");
    assert_eq!(fit, fit_forward_snapshot("fit", window(), spot(), &inputs, &curve).expect("repeat"));
    assert_eq!(inputs, original);
    assert_eq!(fit.lines[0].observation.instrument(), QuoteInstrument::DatedFutureProxy { expiry_unix_ms: Q });
    assert!(fit.markets.market(Q + 1).is_err());
    fn shareable<T: Send + Sync>() {}
    shareable::<ForwardCalibration>();
}

#[test]
fn unrepresentable_implied_factors_fail() {
    let tiny = observation("spot", pair("USD"), QuoteInstrument::Spot, f64::MIN_POSITIVE, f64::MIN_POSITIVE);
    let huge = observation("huge", pair("USD"), QuoteInstrument::Forward { expiry_unix_ms: Q }, f64::MAX, f64::MAX);
    assert!(fit_forward_snapshot("fit", window(), tiny, &[huge], &anchor("USD", NOW, Q, 0.0)).is_err());
}
