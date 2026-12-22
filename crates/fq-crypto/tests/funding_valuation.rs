use approx::assert_abs_diff_eq;
use fq_crypto::*;

const NOW: u64 = 1_797_638_400_000;
const YEAR: u64 = 365 * 86_400_000;
const Q: u64 = YEAR / 4;

fn spec(payoff: Payoff) -> ContractSpec {
    let pair = AssetPair::new(Asset::new("BTC").expect("asset"), Asset::new("USD").expect("asset")).expect("pair");
    ContractSpec::new("paper:BTC:perpetual", 4, pair, ContractKind::Perpetual, payoff, 1.0).expect("contract")
}

fn curve(currency: &str, now: u64, horizon: u64) -> FinancingCurve {
    FinancingCurve::new(
        "paper:discount:v2",
        Asset::new(currency).expect("asset"),
        now,
        RateConvention::Simple,
        vec![RateNode { maturity_unix_ms: now + horizon, annual_rate: 0.2 }],
    )
    .expect("curve")
}

fn event(id: &str, time: u64, source: FundingRateSource, rate: f64) -> FundingEvent {
    FundingEvent::new(id, time, FundingRate::new(rate, 8 * 3_600_000, source, NOW).expect("rate"), -1.0, 100.0).expect("event")
}

#[test]
fn historical_amounts_and_future_source_buckets_remain_separate() {
    let schedule = FundingSchedule::new(
        spec(Payoff::Linear),
        NOW,
        vec![
            event("history", NOW, FundingRateSource::Realized, 0.01),
            event("announced", NOW + Q, FundingRateSource::Announced, 0.02),
            event("forecast", NOW + 2 * Q, FundingRateSource::Forecast, -0.005),
        ],
    )
    .expect("schedule");
    let report = value_funding(&schedule, &curve("USD", NOW, 2 * Q), NOW - 1, NOW + 2 * Q).expect("report");
    assert_abs_diff_eq!(report.realized_amount.amount(), 1.0, epsilon = 1e-14);
    assert_abs_diff_eq!(report.announced_amount.amount(), 2.0, epsilon = 1e-14);
    assert_abs_diff_eq!(report.forecast_amount.amount(), -0.5, epsilon = 1e-14);
    // One half-year simple-zero node gives DF=1/1.1; the quarter-year
    // log-DF interpolation is its square root, not a fresh simple deposit.
    let quarter_discount = 1.0 / 1.1_f64.sqrt();
    assert_abs_diff_eq!(report.announced_present_value.amount(), 2.0 * quarter_discount, epsilon = 1e-14);
    assert_abs_diff_eq!(report.forecast_present_value.amount(), -0.5 / 1.1, epsilon = 1e-14);
    assert_abs_diff_eq!(report.future_present_value.amount(), 2.0 * quarter_discount - 0.5 / 1.1, epsilon = 1e-14);
    assert!(report.lines[0].present_value.is_none());
    assert!(report.lines[0].discount_factor.is_none());
    assert_abs_diff_eq!(report.lines[1].discount_factor.expect("DF"), quarter_discount, epsilon = 1e-14);
    assert_eq!(report.instrument_id, "paper:BTC:perpetual");
    assert_eq!(report.specification_version, 4);
    assert_eq!(report.discount_curve_id, "paper:discount:v2");
    assert_eq!(report.as_of_unix_ms, NOW);
    assert_eq!(report.window_start_exclusive, NOW - 1);
    assert_eq!(report.model_version, 1);
}

#[test]
fn inverse_future_funding_is_discounted_in_coin() {
    let e = FundingEvent::new("inverse", NOW + Q, FundingRate::new(0.0001, 3_600_000, FundingRateSource::Forecast, NOW).expect("rate"), 10_000.0, 8_000.0)
        .expect("event");
    let schedule = FundingSchedule::new(spec(Payoff::Inverse), NOW, vec![e]).expect("schedule");
    let report = value_funding(&schedule, &curve("BTC", NOW, Q), NOW, NOW + Q).expect("report");
    assert_eq!(report.future_present_value.currency().code(), "BTC");
    assert_abs_diff_eq!(report.forecast_amount.amount(), -0.000_125, epsilon = 1e-16);
    assert_abs_diff_eq!(report.future_present_value.amount(), -0.000_125 / 1.05, epsilon = 1e-16);
    assert!(value_funding(&schedule, &curve("USD", NOW, Q), NOW, NOW + Q).is_err());
}

#[test]
fn discount_currency_snapshot_and_coverage_must_match() {
    let schedule = FundingSchedule::new(spec(Payoff::Linear), NOW, vec![event("future", NOW + Q, FundingRateSource::Forecast, 0.01)]).expect("schedule");
    assert!(value_funding(&schedule, &curve("USDC", NOW, Q), NOW, NOW + Q).is_err());
    assert!(value_funding(&schedule, &curve("USD", NOW + 1, Q), NOW, NOW + Q).is_err());
    assert!(value_funding(&schedule, &curve("USD", NOW, Q - 1), NOW, NOW + Q).is_err());
    assert!(value_funding(&schedule, &curve("USD", NOW, Q), NOW + Q, NOW).is_err());
}

#[test]
fn historical_only_and_empty_windows_have_no_future_pv() {
    let schedule = FundingSchedule::new(spec(Payoff::Linear), NOW, vec![event("history", NOW - 1, FundingRateSource::Realized, 0.01)]).expect("schedule");
    let discount = curve("USD", NOW, 1);
    let historical = value_funding(&schedule, &discount, NOW - 2, NOW).expect("history");
    assert_abs_diff_eq!(historical.realized_amount.amount(), 1.0, epsilon = 1e-14);
    assert_abs_diff_eq!(historical.future_present_value.amount(), 0.0, epsilon = 0.0);
    let empty = value_funding(&schedule, &discount, NOW, NOW + Q).expect("empty");
    assert!(empty.lines.is_empty());
    assert_eq!(empty.forecast_amount.currency().code(), "USD");
}

#[test]
fn aggregate_overflow_is_rejected_even_when_individual_events_are_finite() {
    let rate = FundingRate::new(1.0, 1, FundingRateSource::Forecast, NOW).expect("rate");
    let events = [1, 2].into_iter().map(|i| FundingEvent::new(format!("large:{i}"), NOW + i, rate, f64::MAX, 1.0).expect("event")).collect();
    let schedule = FundingSchedule::new(spec(Payoff::Linear), NOW, events).expect("finite individual payments");
    assert!(value_funding(&schedule, &curve("USD", NOW, 2), NOW, NOW + 2).is_err());
}
