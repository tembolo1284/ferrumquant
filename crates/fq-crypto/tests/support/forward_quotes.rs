use fq_crypto::*;

pub fn market(base: &str, quote: &str, price: f64) -> ForwardCalibration {
    let now = 1_797_638_400_000;
    let year = 365 * 86_400_000;
    let pair = AssetPair::new(Asset::new(base).expect("base"), Asset::new(quote).expect("quote")).expect("pair");
    let make = |id, kind, bid, ask| {
        PriceObservation::new(
            id,
            7,
            pair.clone(),
            kind,
            BidAsk::new(bid, ask).expect("prices"),
            "synthetic:v1",
            ObservationTimes { source_unix_ms: now - 100, received_unix_ms: now },
        )
        .expect("observation")
    };
    let spot = make("spot", QuoteInstrument::Spot, 0.99 * price, 1.01 * price);
    let dated = [
        make("quarter", QuoteInstrument::Forward { expiry_unix_ms: now + year / 4 }, 1.09 * price, 1.11 * price),
        make("half", QuoteInstrument::DatedFutureProxy { expiry_unix_ms: now + year / 2 }, 1.20 * price, 1.22 * price),
    ];
    let anchor = FinancingCurve::new(
        "quote:v1",
        pair.quote().clone(),
        now,
        RateConvention::Continuous,
        vec![RateNode { maturity_unix_ms: now + year / 2, annual_rate: 0.04 }],
    )
    .expect("curve");
    fit_forward_snapshot("fixture:v1", QuoteWindow::new(now, 100, 0), spot, &dated, &anchor).expect("fit")
}

pub fn option(calibration: &ForwardCalibration, expiry: u64, kind: OptionType, settlement: OptionSettlement) -> EuropeanOption {
    EuropeanOption::new("option:v1", 3, calibration.spot_observation.pair().clone(), kind, calibration.spot_observation.prices().mid(), expiry, 0.25)
        .expect("option")
        .with_settlement(settlement)
}
