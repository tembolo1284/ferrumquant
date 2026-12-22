use approx::assert_abs_diff_eq;
use fq_crypto::*;

const NOW: u64 = 1_797_638_400_000;
const HOUR: u64 = 3_600_000;

fn contract(payoff: Payoff, quote: &str) -> ContractSpec {
    let pair = AssetPair::new(Asset::new("BTC").expect("asset"), Asset::new(quote).expect("asset")).expect("pair");
    ContractSpec::new("paper:BTC:perpetual", 3, pair, ContractKind::Perpetual, payoff, 1.0).expect("contract")
}

fn event(id: &str, time: u64, source: FundingRateSource, rate: f64, quantity: f64, price: f64) -> FundingEvent {
    FundingEvent::new(id, time, FundingRate::new(rate, 8 * HOUR, source, NOW).expect("rate"), quantity, price).expect("event")
}

#[test]
fn published_linear_and_inverse_reference_payments_match() {
    // Bybit's published examples, expressed as signed cash to the holder:
    // linear 10 BTC * 8,000 USDT * 0.01%; inverse 10,000 USD / 8,000 * 0.01%.
    for (payoff, quote, quantity, expected, currency) in [(Payoff::Linear, "USDT", 10.0, -8.0, "USDT"), (Payoff::Inverse, "USD", 10_000.0, -0.000_125, "BTC")] {
        for (sign, rate_sign) in [(1.0, 1.0), (-1.0, 1.0), (1.0, -1.0)] {
            let e = event("reference", NOW + HOUR, FundingRateSource::Forecast, rate_sign * 0.0001, sign * quantity, 8_000.0);
            let schedule = FundingSchedule::new(contract(payoff, quote), NOW, vec![e]).expect("schedule");
            let flows = schedule.cashflows(NOW, NOW + HOUR).expect("flows");
            assert_abs_diff_eq!(flows[0].amount.amount(), expected * sign * rate_sign, epsilon = 1e-14);
            assert_eq!(flows[0].amount.currency().code(), currency);
        }
    }
}

#[test]
fn event_specific_positions_prices_and_irregular_spacing_are_used_once() {
    let events = vec![
        event("first", NOW + HOUR, FundingRateSource::Announced, 0.001, -2.0, 100.0),
        event("flat", NOW + 2 * HOUR, FundingRateSource::Forecast, 0.001, 0.0, 150.0),
        event("last", NOW + 4 * HOUR, FundingRateSource::Forecast, -0.001, 3.0, 200.0),
    ];
    let schedule = FundingSchedule::new(contract(Payoff::Linear, "USD"), NOW, events).expect("schedule");
    let flows = schedule.cashflows(NOW, NOW + 4 * HOUR).expect("flows");
    for (flow, expected) in flows.iter().zip([0.2, 0.0, 0.6]) {
        assert_abs_diff_eq!(flow.amount.amount(), expected, epsilon = 1e-14);
    }
    assert_eq!(flows[0].event.rate().reference_period_ms(), 8 * HOUR);
    assert_abs_diff_eq!(flows[2].event.signed_contracts(), 3.0, epsilon = 0.0);
    assert_abs_diff_eq!(flows[2].event.notional_price(), 200.0, epsilon = 0.0);
}

#[test]
fn windows_are_start_exclusive_end_inclusive_without_prorating() {
    let schedule = FundingSchedule::new(
        contract(Payoff::Linear, "USD"),
        NOW,
        vec![event("a", NOW + HOUR, FundingRateSource::Forecast, 0.01, 1.0, 100.0), event("b", NOW + 2 * HOUR, FundingRateSource::Forecast, 0.01, 1.0, 100.0)],
    )
    .expect("schedule");
    let first = schedule.cashflows(NOW + HOUR / 2, NOW + HOUR).expect("flows");
    let second = schedule.cashflows(NOW + HOUR, NOW + 2 * HOUR).expect("flows");
    assert_eq!(first[0].event.event_id(), "a");
    assert_eq!(second[0].event.event_id(), "b");
    assert_abs_diff_eq!(first[0].amount.amount(), -1.0, epsilon = 1e-14);
    assert!(schedule.cashflows(NOW + HOUR, NOW + HOUR).expect("empty").is_empty());
    assert!(schedule.cashflows(NOW + HOUR, NOW).is_err());
}

#[test]
fn duplicated_ids_and_unordered_payment_times_are_rejected() {
    let a = event("a", NOW + HOUR, FundingRateSource::Forecast, 0.01, 1.0, 100.0);
    let b = event("b", NOW + 2 * HOUR, FundingRateSource::Forecast, 0.01, 1.0, 100.0);
    let same_id = event("a", NOW + 2 * HOUR, FundingRateSource::Forecast, 0.01, 1.0, 100.0);
    for events in [vec![a.clone(), a.clone()], vec![b, a.clone()], vec![a, same_id]] {
        assert!(FundingSchedule::new(contract(Payoff::Linear, "USD"), NOW, events).is_err());
    }
}

#[test]
fn evidence_and_source_timing_prevent_snapshot_lookahead() {
    let spec = contract(Payoff::Linear, "USD");
    for (time, source) in [(NOW + HOUR, FundingRateSource::Realized), (NOW, FundingRateSource::Forecast), (NOW - HOUR, FundingRateSource::Announced)] {
        assert!(FundingSchedule::new(spec.clone(), NOW, vec![event("bad", time, source, 0.01, 1.0, 100.0)]).is_err());
    }
    let later_rate = FundingRate::new(0.01, HOUR, FundingRateSource::Forecast, NOW + 1).expect("rate");
    let later = FundingEvent::new("later", NOW + HOUR, later_rate, 1.0, 100.0).expect("event");
    assert!(FundingSchedule::new(spec.clone(), NOW, vec![later]).is_err());
    // A historical event may be observed/corrected after its payment time.
    assert!(FundingSchedule::new(spec, NOW, vec![event("historical", NOW - HOUR, FundingRateSource::Realized, 0.01, 1.0, 100.0)]).is_ok());
}

#[test]
fn invalid_event_inputs_contract_kind_and_arithmetic_fail() {
    let rate = FundingRate::new(0.01, HOUR, FundingRateSource::Forecast, NOW).expect("rate");
    for id in ["", "bad id", "bad\n"] {
        assert!(FundingEvent::new(id, NOW + HOUR, rate, 1.0, 100.0).is_err());
    }
    for price in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(FundingEvent::new("bad", NOW + HOUR, rate, 1.0, price).is_err());
    }
    assert!(FundingEvent::new("bad", NOW + HOUR, rate, f64::NAN, 100.0).is_err());
    let spec = contract(Payoff::Linear, "USD");
    let dated =
        ContractSpec::new("dated", 1, spec.pair().clone(), ContractKind::DatedFuture { expiry_unix_ms: NOW + HOUR }, Payoff::Linear, 1.0).expect("contract");
    assert!(FundingSchedule::new(dated, NOW, vec![]).is_err());
    assert!(FundingSchedule::new(spec.clone(), NOW, vec![event("overflow", NOW + HOUR, FundingRateSource::Forecast, 0.01, f64::MAX, 100.0)]).is_err());
    assert!(FundingSchedule::new(spec, NOW, vec![]).expect("empty").events().is_empty());
}
