use fq_crypto::*;

pub fn market(base: &str, quote: &str, price: f64, convention: RateConvention) -> ForwardCalibration {
    let now = 1_797_638_400_000;
    let year = 365 * 86_400_000;
    let pair = AssetPair::new(Asset::new(base).expect("base"), Asset::new(quote).expect("quote")).expect("pair");
    let observe = |id, kind, mid: f64| {
        PriceObservation::new(
            id,
            7,
            pair.clone(),
            kind,
            BidAsk::new(mid, mid).expect("price"),
            "synthetic:anchor:v1",
            ObservationTimes { source_unix_ms: now, received_unix_ms: now },
        )
        .expect("observation")
    };
    let spot = observe("spot", QuoteInstrument::Spot, price);
    let dated = [
        observe("quarter", QuoteInstrument::Forward { expiry_unix_ms: now + year / 4 }, 1.1 * price),
        observe("half", QuoteInstrument::DatedFutureProxy { expiry_unix_ms: now + year / 2 }, 1.21 * price),
    ];
    let anchor = FinancingCurve::new(
        "anchor:v1",
        pair.quote().clone(),
        now,
        convention,
        vec![
            RateNode { maturity_unix_ms: now + year / 4, annual_rate: 0.03 },
            RateNode { maturity_unix_ms: now + year / 2, annual_rate: 0.05 },
            RateNode { maturity_unix_ms: now + year, annual_rate: 0.06 },
        ],
    )
    .expect("curve");
    fit_forward_snapshot("fixture:v1", QuoteWindow::new(now, 0, 0), spot, &dated, &anchor).expect("fit")
}

pub fn option(calibration: &ForwardCalibration, expiry: u64, settlement: OptionSettlement) -> EuropeanOption {
    EuropeanOption::new(
        "option:v1",
        3,
        calibration.spot_observation.pair().clone(),
        OptionType::Call,
        calibration.spot_observation.prices().mid(),
        expiry,
        0.25,
    )
    .expect("option")
    .with_settlement(settlement)
}
