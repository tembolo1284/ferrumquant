use approx::assert_abs_diff_eq;
use fq_crypto::*;

const NOW: u64 = 1_797_638_400_000;
const Q: u64 = NOW + 365 * 86_400_000 / 4;
const H: u64 = NOW + 365 * 86_400_000 / 2;

fn strip(later_discount: f64) -> MarketStrip {
    let pair = AssetPair::new(Asset::new("BTC").expect("asset"), Asset::new("USD").expect("asset")).expect("pair");
    MarketStrip::new(
        SpotQuote::new(pair, 100.0, NOW).expect("spot"),
        vec![
            ForwardQuote { expiry_unix_ms: Q, forward: 100.0, quote_discount: 1.0 },
            ForwardQuote { expiry_unix_ms: H, forward: 100.0, quote_discount: later_discount },
        ],
    )
    .expect("strip")
}

fn slices(first: f64, last: f64) -> Vec<SurfaceSlice> {
    vec![SurfaceSlice { expiry_unix_ms: Q, volatilities: vec![first; 3] }, SurfaceSlice { expiry_unix_ms: H, volatilities: vec![last; 3] }]
}

#[test]
fn falling_volatility_can_have_increasing_total_variance() {
    let surface = VolSurface::new(strip(1.0), vec![0.8, 1.0, 1.2], slices(0.4, 0.3), 5.0).expect("valid calendar");
    assert_abs_diff_eq!(surface.volatility(H, 100.0).expect("IV"), 0.3, epsilon = 1e-9);
    assert!(VolSurface::new(strip(1.0), vec![0.8, 1.0, 1.2], slices(0.6, 0.1), 5.0).is_err());
}

#[test]
fn discount_changes_do_not_fake_calendar_crossings() {
    let surface = VolSurface::new(strip(0.2), vec![0.8, 1.0, 1.2], slices(0.4, 0.4), 5.0).expect("surface");
    let near = surface.call_price(Q, 100.0).expect("near").amount();
    let far = surface.call_price(H, 100.0).expect("far").amount();
    assert!(far < near);
    assert!(far / 0.2 > near);
}

#[test]
fn malformed_rows_and_outside_queries_are_rejected() {
    assert!(VolSurface::new(strip(1.0), vec![0.8, 0.8, 1.2], slices(0.4, 0.4), 5.0).is_err());
    let mut malformed = slices(0.4, 0.4);
    malformed[1].volatilities.pop();
    assert!(VolSurface::new(strip(1.0), vec![0.8, 1.0, 1.2], malformed, 5.0).is_err());
    assert!(VolSurface::new(strip(1.0), vec![0.8, 1.0, 1.2], slices(0.4, f64::NAN), 5.0).is_err());
    let mut reversed = slices(0.4, 0.4);
    reversed.reverse();
    assert!(VolSurface::new(strip(1.0), vec![0.8, 1.0, 1.2], reversed, 5.0).is_err());
    let surface = VolSurface::new(strip(1.0), vec![0.8, 1.0, 1.2], slices(0.4, 0.4), 5.0).expect("surface");
    assert!(surface.volatility(Q - 1, 100.0).is_err());
    assert!(surface.volatility(H + 1, 100.0).is_err());
    assert!(surface.volatility(Q, 130.0).is_err());
    assert!(surface.volatility(Q, f64::NAN).is_err());
}

#[test]
fn zero_strike_boundary_detects_a_previously_unchecked_butterfly() {
    let market = strip(1.0).market(Q).expect("market");
    let mut nodes = Vec::new();
    // Include (K=0,C=100): slopes -0.5 then -0.75 are nonconvex.
    for (strike, price) in [(80.0, 60.0), (100.0, 45.0)] {
        let option = EuropeanOption::new("call", 1, market.spot().pair().clone(), OptionType::Call, strike, Q, 1.0).expect("option");
        let premium = Money::new(price, market.spot().pair().quote().clone()).expect("premium");
        nodes.push((strike, implied_volatility(&option, &market, &premium, 5.0).expect("IV")));
    }
    assert!(VolSmile::new(market, &nodes, 5.0).is_err());
}

#[test]
fn volatility_shocks_are_revalidated_without_floors() {
    let surface = VolSurface::new(strip(1.0), vec![0.8, 1.0, 1.2], slices(0.4, 0.4), 5.0).expect("surface");
    assert!(surface.with_volatility_shift(-0.5).is_err());
    let shifted = surface.with_volatility_shift(0.1).expect("shift");
    assert_abs_diff_eq!(shifted.volatility(Q, 100.0).expect("IV"), 0.5, epsilon = 1e-9);
    assert_abs_diff_eq!(surface.volatility(Q, 100.0).expect("base IV"), 0.4, epsilon = 1e-9);
}

#[test]
fn bounded_iv_search_can_reject_an_interior_query() {
    let surface = VolSurface::new(strip(1.0), vec![0.8, 1.0, 1.2], slices(0.4, 0.4), 0.4).expect("surface");
    // A call-price chord can imply more volatility than either endpoint.
    assert!(surface.volatility(Q, 90.0).is_err());
}

#[test]
fn positive_shifted_volatilities_can_still_violate_calendar_order() {
    let surface = VolSurface::new(strip(1.0), vec![0.8, 1.0, 1.2], slices(0.8, 0.6), 5.0).expect("surface");
    assert!(surface.with_volatility_shift(-0.3).is_err());
}

#[test]
fn boundary_roundoff_is_tolerated_without_economic_extrapolation() {
    let original = strip(1.0);
    let quotes = original.quotes().iter().map(|quote| ForwardQuote { forward: 160.39, ..*quote }).collect();
    let markets = MarketStrip::new(original.spot().clone(), quotes).expect("markets");
    let surface = VolSurface::new(markets, vec![0.8, 1.0, 1.2], slices(0.4, 0.4), 5.0).expect("surface");
    let forward = surface.markets().market(Q).expect("market").forward();
    assert!(surface.volatility(Q, forward * 0.8).is_ok());
    assert!(surface.volatility(Q, forward * 0.799999).is_err());
}
