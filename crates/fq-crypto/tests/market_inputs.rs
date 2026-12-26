use approx::assert_abs_diff_eq;
use fq_crypto::*;

const NOW: u64 = 1_797_638_400_000;

fn observation(kind: QuoteInstrument, source: u64, received: u64) -> PriceObservation {
    let pair = AssetPair::new(Asset::new("BTC").expect("asset"), Asset::new("USD").expect("asset")).expect("pair");
    PriceObservation::new(
        "paper:BTCUSD",
        2,
        pair,
        kind,
        BidAsk::new(99.0, 101.0).expect("prices"),
        "fixture:v1",
        ObservationTimes { source_unix_ms: source, received_unix_ms: received },
    )
    .expect("observation")
}

#[test]
fn prices_reject_crossed_nonpositive_and_nonfinite_inputs() {
    for (bid, ask) in [(0.0, 1.0), (-1.0, 1.0), (2.0, 1.0), (1.0, f64::INFINITY), (f64::NAN, 1.0)] {
        assert!(BidAsk::new(bid, ask).is_err());
    }
    let quote = BidAsk::new(99.0, 101.0).expect("prices");
    assert_abs_diff_eq!(quote.bid(), 99.0, epsilon = 0.0);
    assert_abs_diff_eq!(quote.ask(), 101.0, epsilon = 0.0);
    assert_abs_diff_eq!(quote.mid(), 100.0, epsilon = 0.0);
    assert!(BidAsk::new(f64::MAX, f64::MAX).expect("large valid quote").mid().is_finite());
}

#[test]
fn source_and_receive_ages_have_separate_limits() {
    let window = QuoteWindow::new(NOW, 2_000, 500);
    let accepted = observation(QuoteInstrument::Spot, NOW - 2_000, NOW - 500);
    assert!(window.validate(&accepted).is_ok());
    assert!(window.validate(&observation(QuoteInstrument::Spot, NOW - 2_001, NOW - 500)).is_err());
    assert!(window.validate(&observation(QuoteInstrument::Spot, NOW - 2_000, NOW - 501)).is_err());
    assert!(QuoteWindow::new(NOW, 0, 0).validate(&observation(QuoteInstrument::Spot, NOW, NOW)).is_ok());
}

#[test]
fn reversed_future_and_expired_timestamps_fail() {
    let window = QuoteWindow::new(NOW, u64::MAX, u64::MAX);
    for (source, received) in [(NOW + 1, NOW + 1), (NOW, NOW - 1)] {
        assert!(window.validate(&observation(QuoteInstrument::Spot, source, received)).is_err());
    }
    for expiry in [NOW - 1, NOW] {
        assert!(window.validate(&observation(QuoteInstrument::Forward { expiry_unix_ms: expiry }, NOW, NOW)).is_err());
    }
    assert!(window.validate(&observation(QuoteInstrument::DatedFutureProxy { expiry_unix_ms: NOW + 1 }, NOW, NOW)).is_ok());
}

#[test]
fn identity_version_kind_and_original_evidence_are_retained() {
    let q = observation(QuoteInstrument::Forward { expiry_unix_ms: NOW + 1 }, NOW - 1, NOW);
    assert_eq!(q.instrument_id(), "paper:BTCUSD");
    assert_eq!(q.specification_version(), 2);
    assert_eq!(q.source_id(), "fixture:v1");
    assert_eq!(q.times().source_unix_ms, NOW - 1);
    assert_eq!(q.pair().quote().code(), "USD");
    for (id, version, source) in [("", 1, "ok"), ("bad id", 1, "ok"), ("ok", 0, "ok"), ("ok", 1, "bad source")] {
        assert!(PriceObservation::new(id, version, q.pair().clone(), q.instrument(), q.prices(), source, q.times()).is_err());
    }
    assert!(PriceObservation::new("ok", 1, q.pair().clone(), QuoteInstrument::Forward { expiry_unix_ms: 0 }, q.prices(), "ok", q.times()).is_err());
    fn shareable<T: Send + Sync>() {}
    shareable::<PriceObservation>();
    shareable::<QuoteWindow>();
}
