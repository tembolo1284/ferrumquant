use approx::assert_abs_diff_eq;
use fq_crypto::*;

const NOW: u64 = 1_797_638_400_000;
const EXPIRY: u64 = NOW + 365 * 86_400_000 / 2;

#[test]
fn calibrated_markets_feed_existing_option_prices_and_risk_in_each_currency() {
    for (base, quote, spot_mid) in [("BTC", "USD", 60_000.0), ("ETH", "USDC", 3_000.0), ("SOL", "EUR", 100.0)] {
        let pair = AssetPair::new(Asset::new(base).expect("asset"), Asset::new(quote).expect("asset")).expect("pair");
        let times = ObservationTimes { source_unix_ms: NOW, received_unix_ms: NOW };
        let spot = PriceObservation::new("spot", 1, pair.clone(), QuoteInstrument::Spot, BidAsk::new(spot_mid, spot_mid).expect("prices"), "fixture", times)
            .expect("spot");
        let forward_mid = spot_mid * 1.02;
        let dated = PriceObservation::new(
            "forward",
            1,
            pair.clone(),
            QuoteInstrument::Forward { expiry_unix_ms: EXPIRY },
            BidAsk::new(forward_mid, forward_mid).expect("prices"),
            "fixture",
            times,
        )
        .expect("forward");
        let anchor = FinancingCurve::new(
            "explicit:quote:v1",
            pair.quote().clone(),
            NOW,
            RateConvention::Continuous,
            vec![RateNode { maturity_unix_ms: EXPIRY, annual_rate: 0.05 }],
        )
        .expect("anchor");
        let fit = fit_forward_snapshot("fixture", QuoteWindow::new(NOW, 0, 0), spot, &[dated], &anchor).expect("fit");
        let market = fit.markets.market(EXPIRY).expect("market");
        let call = EuropeanOption::new("call", 1, pair.clone(), OptionType::Call, spot_mid, EXPIRY, 0.1).expect("call");
        let put = EuropeanOption::new("put", 1, pair, OptionType::Put, spot_mid, EXPIRY, 0.1).expect("put");
        let c = market.risk(&call, 0.6, 2.0).expect("risk");
        let p = market.value(&put, 0.6, 2.0).expect("put");
        assert_eq!(c.valuation.quote_value.currency().code(), quote);
        assert_abs_diff_eq!(c.valuation.quote_value.amount() - p.quote_value.amount(), 0.2 * (-0.025_f64).exp() * (forward_mid - spot_mid), epsilon = 1e-8);
        assert_abs_diff_eq!(fit.lines[0].annualized_log_carry_bid, fit.lines[0].annualized_log_carry_ask, epsilon = 1e-13);
        let coin_call = call.with_settlement(OptionSettlement::Base);
        let coin = market.risk(&coin_call, 0.6, 2.0).expect("coin risk");
        assert_eq!(coin.valuation.settlement_value.currency().code(), base);
        assert_abs_diff_eq!(coin.valuation.settlement_value.amount(), c.valuation.quote_value.amount() / spot_mid, epsilon = 1e-12);
        // A denomination is not an implicit FX route or stablecoin peg.
        assert!(fit.markets.spot().convert(&Money::new(1.0, Asset::new("JPY").expect("asset")).expect("money")).is_err());
    }
}

#[test]
fn price_ratio_bands_include_both_legs_spreads() {
    let pair = AssetPair::new(Asset::new("BTC").expect("asset"), Asset::new("USD").expect("asset")).expect("pair");
    let make = |id, kind, bid, ask| {
        PriceObservation::new(
            id,
            1,
            pair.clone(),
            kind,
            BidAsk::new(bid, ask).expect("prices"),
            "fixture",
            ObservationTimes { source_unix_ms: NOW, received_unix_ms: NOW },
        )
        .expect("observation")
    };
    let anchor =
        FinancingCurve::new("quote", pair.quote().clone(), NOW, RateConvention::Continuous, vec![RateNode { maturity_unix_ms: EXPIRY, annual_rate: 0.0 }])
            .expect("anchor");
    let fit = fit_forward_snapshot(
        "bands",
        QuoteWindow::new(NOW, 0, 0),
        make("spot", QuoteInstrument::Spot, 99.0, 101.0),
        &[make("dated", QuoteInstrument::Forward { expiry_unix_ms: EXPIRY }, 102.0, 104.0)],
        &anchor,
    )
    .expect("fit");
    assert_abs_diff_eq!(fit.lines[0].annualized_log_carry_bid, (102.0_f64 / 101.0).ln() / 0.5, epsilon = 1e-13);
    assert_abs_diff_eq!(fit.lines[0].annualized_log_carry_ask, (104.0_f64 / 99.0).ln() / 0.5, epsilon = 1e-13);
}
