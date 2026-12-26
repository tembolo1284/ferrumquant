use fq_crypto::*;

const NOW: u64 = 1_797_638_400_000;
const EXPIRY: u64 = NOW + 365 * 86_400_000 / 2;

fn pair() -> AssetPair {
    AssetPair::new(Asset::new("BTC").expect("asset"), Asset::new("USD").expect("asset")).expect("pair")
}

fn market(expiry: u64) -> OptionMarket {
    OptionMarket::new(SpotQuote::new(pair(), 100.0, NOW).expect("spot"), CarryFactors::new(pair(), NOW, expiry, 1.0, 1.0).expect("carry")).expect("market")
}

fn option(pair: AssetPair, expiry: u64) -> EuropeanOption {
    EuropeanOption::new("paper:risk", 1, pair, OptionType::Call, 100.0, expiry, 1.0).expect("option")
}

#[test]
fn risk_rejects_degenerate_volatility_without_changing_existing_pricing() {
    let market = market(EXPIRY);
    let option = option(pair(), EXPIRY);
    assert!(market.value(&option, 0.0, 1.0).is_ok());
    for bad in [0.0, -0.1, f64::NAN, f64::INFINITY] {
        assert!(market.risk(&option, bad, 1.0).is_err());
        assert!(market.risk(&option, bad, 0.0).is_err());
    }
    let tiny_time = NOW + 1;
    assert!(self::market(tiny_time).risk(&self::option(pair(), tiny_time), f64::from_bits(1), 1.0).is_err());
    assert!(self::market(tiny_time).risk(&self::option(pair(), tiny_time), 0.6, 1.0).is_ok());
}

#[test]
fn risk_rejects_nonfinite_quantities_mismatched_contracts_and_overflow() {
    let market = market(EXPIRY);
    let option = option(pair(), EXPIRY);
    for quantity in [f64::NAN, f64::INFINITY, f64::MAX] {
        assert!(market.risk(&option, 0.6, quantity).is_err());
    }
    assert!(market.risk(&self::option(pair(), EXPIRY + 1), 0.6, 1.0).is_err());
    let other = AssetPair::new(Asset::new("BTC").expect("asset"), Asset::new("USDC").expect("asset")).expect("pair");
    assert!(market.risk(&self::option(other, EXPIRY), 0.6, 1.0).is_err());
}

#[test]
fn book_rejects_unsupported_pairs_expiries_and_strikes() {
    let quotes = vec![
        ForwardQuote { expiry_unix_ms: NOW + 1_000, forward: 100.0, quote_discount: 1.0 },
        ForwardQuote { expiry_unix_ms: EXPIRY, forward: 100.0, quote_discount: 1.0 },
    ];
    let strip = MarketStrip::new(SpotQuote::new(pair(), 100.0, NOW).expect("spot"), quotes).expect("markets");
    let surface = VolSurface::new(
        strip,
        vec![0.8, 1.0, 1.2],
        vec![SurfaceSlice { expiry_unix_ms: NOW + 1_000, volatilities: vec![0.6; 3] }, SurfaceSlice { expiry_unix_ms: EXPIRY, volatilities: vec![0.6; 3] }],
        5.0,
    )
    .expect("surface");
    let other_pair = AssetPair::new(Asset::new("ETH").expect("asset"), Asset::new("USD").expect("asset")).expect("pair");
    let outside_strike = EuropeanOption::new("outside", 1, pair(), OptionType::Call, 200.0, EXPIRY, 1.0).expect("option");
    for option in [self::option(other_pair, EXPIRY), self::option(pair(), EXPIRY + 1), outside_strike] {
        assert!(risk_option_book(&surface, &[SurfacePosition::new(option, 1.0).expect("position")]).is_err());
    }
}

#[test]
fn zero_iv_books_keep_value_support_but_reject_differential_risk() {
    let first = NOW + 86_400_000;
    let strip = MarketStrip::new(
        SpotQuote::new(pair(), 100.0, NOW).expect("spot"),
        vec![
            ForwardQuote { expiry_unix_ms: first, forward: 100.0, quote_discount: 1.0 },
            ForwardQuote { expiry_unix_ms: EXPIRY, forward: 100.0, quote_discount: 1.0 },
        ],
    )
    .expect("markets");
    let surface = VolSurface::new(
        strip,
        vec![0.8, 1.0, 1.2],
        vec![SurfaceSlice { expiry_unix_ms: first, volatilities: vec![0.0; 3] }, SurfaceSlice { expiry_unix_ms: EXPIRY, volatilities: vec![0.0; 3] }],
        5.0,
    )
    .expect("surface");
    let positions = [SurfacePosition::new(option(pair(), EXPIRY), 1.0).expect("position")];
    assert!(value_option_book(&surface, &positions).is_ok());
    assert!(risk_option_book(&surface, &positions).is_err());
}

#[test]
fn risk_types_support_shared_read_only_use() {
    fn shareable<T: Send + Sync>() {}
    shareable::<CarryGreeks>();
    shareable::<OptionRisk>();
    shareable::<ExpiryRisk>();
    shareable::<OptionBookRisk>();
}
