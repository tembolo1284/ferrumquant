use approx::assert_abs_diff_eq;
use fq_crypto::*;

const NOW: u64 = 1_797_638_400_000;
const Q: u64 = NOW + 365 * 86_400_000 / 4;
const H: u64 = NOW + 365 * 86_400_000 / 2;

fn strip() -> MarketStrip {
    let pair = AssetPair::new(Asset::new("BTC").expect("asset"), Asset::new("USD").expect("asset")).expect("pair");
    MarketStrip::new(
        SpotQuote::new(pair, 100.0, NOW).expect("spot"),
        vec![
            ForwardQuote { expiry_unix_ms: Q, forward: 100.0, quote_discount: 0.95 },
            ForwardQuote { expiry_unix_ms: H, forward: 110.0, quote_discount: 0.90 },
        ],
    )
    .expect("strip")
}

fn surface() -> VolSurface {
    VolSurface::new(
        strip(),
        vec![0.8, 1.0, 1.2],
        vec![SurfaceSlice { expiry_unix_ms: Q, volatilities: vec![0.4; 3] }, SurfaceSlice { expiry_unix_ms: H, volatilities: vec![0.4; 3] }],
        5.0,
    )
    .expect("surface")
}

#[test]
fn forward_and_discount_interpolate_in_log_space() {
    let strip = strip();
    let market = strip.market((Q + H) / 2).expect("middle");
    assert_abs_diff_eq!(market.forward(), (100.0_f64 * 110.0).sqrt(), epsilon = 1e-10);
    assert_abs_diff_eq!(market.carry().quote_discount(), (0.95_f64 * 0.90).sqrt(), epsilon = 1e-12);
    assert_abs_diff_eq!(strip.market(Q).expect("node").forward(), 100.0, epsilon = 1e-12);
    assert!(strip.market(Q - 1).is_err());
    assert!(strip.market(H + 1).is_err());
}

#[test]
fn quote_rate_shock_preserves_base_factors() {
    let strip = strip();
    let shocked = strip.shocked(1.05, 0.01).expect("shock");
    for expiry in [Q, H] {
        let before = strip.market(expiry).expect("before");
        let after = shocked.market(expiry).expect("after");
        let time = before.time_to_expiry_years();
        assert_abs_diff_eq!(after.forward(), before.forward() * 1.05 * (0.01 * time).exp(), epsilon = 1e-10);
        assert_abs_diff_eq!(after.carry().quote_discount(), before.carry().quote_discount() * (-0.01 * time).exp(), epsilon = 1e-12);
        assert_abs_diff_eq!(after.carry().base_discount(), before.carry().base_discount(), epsilon = 1e-12);
    }
    assert_abs_diff_eq!(strip.spot().price(), 100.0, epsilon = 1e-12);
}

#[test]
fn strip_rejects_invalid_quote_order_and_numbers() {
    let strip = strip();
    assert!(MarketStrip::new(strip.spot().clone(), vec![]).is_err());
    let mut quotes = strip.quotes().to_vec();
    quotes.reverse();
    assert!(MarketStrip::new(strip.spot().clone(), quotes).is_err());
    for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        let mut quotes = strip.quotes().to_vec();
        quotes[0].forward = bad;
        assert!(MarketStrip::new(strip.spot().clone(), quotes).is_err());
    }
}

#[test]
fn surface_nodes_and_currency_conversion_are_consistent() {
    let surface = surface();
    assert_abs_diff_eq!(surface.volatility(Q, 100.0).expect("IV"), 0.4, epsilon = 1e-9);
    let option = EuropeanOption::new("coin:call", 1, surface.markets().spot().pair().clone(), OptionType::Call, 100.0, Q, 1.0)
        .expect("option")
        .with_settlement(OptionSettlement::Base);
    let value = surface.value(&option, 2.0).expect("value");
    assert_abs_diff_eq!(value.quote_value.amount(), 2.0 * surface.call_price(Q, 100.0).expect("price").amount(), epsilon = 1e-8);
    assert_abs_diff_eq!(value.settlement_value.amount() * 100.0, value.quote_value.amount(), epsilon = 1e-10);
}

#[test]
fn maturity_interpolation_uses_normalized_calls() {
    let surface = surface();
    let expiry = (Q + H) / 2;
    let market = surface.markets().market(expiry).expect("market");
    let normalized = surface.call_price(expiry, market.forward()).expect("call").amount() / (market.forward() * market.carry().quote_discount());
    // Independent ATM normal-CDF references for sigma=0.4 at T=0.25/0.5.
    let expected = (0.079_655_674_554_057_98 + 0.112_462_916_018_284_9) / 2.0;
    assert_abs_diff_eq!(normalized, expected, epsilon = 1e-12);
}

#[test]
fn interpolated_rectangle_keeps_convexity_and_calendar_order() {
    let surface = surface();
    let mut previous = vec![0.0; 5];
    for step in 0..=4 {
        let expiry = Q + (H - Q) * step / 4;
        let market = surface.markets().market(expiry).expect("market");
        let row: Vec<_> = [0.8, 0.9, 1.0, 1.1, 1.2]
            .iter()
            .map(|x| surface.call_price(expiry, x * market.forward()).expect("call").amount() / (market.forward() * market.carry().quote_discount()))
            .collect();
        for (now, before) in row.iter().zip(&previous) {
            assert!(now + 1e-10 >= *before);
        }
        for triple in row.windows(3) {
            assert!(triple[0] - 2.0 * triple[1] + triple[2] >= -1e-10);
        }
        previous = row;
    }
}
