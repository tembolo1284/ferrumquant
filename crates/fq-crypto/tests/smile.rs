use approx::assert_abs_diff_eq;
use fq_crypto::*;

const NOW: u64 = 1_797_638_400_000;
const EXPIRY: u64 = NOW + 365 * 86_400_000 / 2;

fn market() -> OptionMarket {
    let pair = AssetPair::new(Asset::new("BTC").expect("asset"), Asset::new("USD").expect("asset")).expect("pair");
    OptionMarket::new(SpotQuote::new(pair.clone(), 100.0, NOW).expect("spot"), CarryFactors::new(pair, NOW, EXPIRY, 0.97, 0.97).expect("carry"))
        .expect("market")
}

#[test]
fn smile_interpolates_prices_and_preserves_nodal_volatilities() {
    let market = market();
    let smile = VolSmile::new(market.clone(), &[(80.0, 0.4), (100.0, 0.4), (120.0, 0.4)], 5.0).expect("smile");
    let midpoint = (smile.call_price(80.0).expect("price").amount() + smile.call_price(100.0).expect("price").amount()) / 2.0;
    assert_abs_diff_eq!(smile.call_price(90.0).expect("interpolation").amount(), midpoint, epsilon = 1e-12);
    assert_abs_diff_eq!(smile.volatility(100.0).expect("node"), 0.4, epsilon = 1e-12);
    let option = EuropeanOption::new("call", 1, market.spot().pair().clone(), OptionType::Call, 90.0, EXPIRY, 2.0).expect("option");
    assert_abs_diff_eq!(smile.value(&option, -3.0).expect("value").quote_value.amount(), -6.0 * midpoint, epsilon = 1e-8);
    assert!(smile.volatility(70.0).is_err());
    assert!(smile.volatility(130.0).is_err());
    assert!(smile.volatility(f64::NAN).is_err());
}

#[test]
fn nonconvex_call_grid_is_rejected_even_when_prices_decrease() {
    let market = market();
    let mut nodes = Vec::new();
    // Slopes -0.25 then -0.50 violate convexity independently of any model.
    for (strike, price) in [(80.0, 25.0), (100.0, 20.0), (120.0, 10.0)] {
        let option = EuropeanOption::new("call", 1, market.spot().pair().clone(), OptionType::Call, strike, EXPIRY, 1.0).expect("option");
        let premium = Money::new(price, market.spot().pair().quote().clone()).expect("money");
        nodes.push((strike, implied_volatility(&option, &market, &premium, 5.0).expect("IV")));
    }
    assert!(VolSmile::new(market, &nodes, 5.0).is_err());
}

#[test]
fn unordered_nonfinite_and_call_spread_violations_are_rejected() {
    for nodes in [
        vec![],
        vec![(100.0, 0.4)],
        vec![(100.0, 0.4), (100.0, 0.5)],
        vec![(100.0, 0.4), (80.0, 0.4)],
        vec![(80.0, 0.0), (100.0, 5.0)],
        vec![(80.0, 0.4), (100.0, f64::NAN)],
    ] {
        assert!(VolSmile::new(market(), &nodes, 5.0).is_err());
    }
    assert!(VolSmile::new(market(), &[(80.0, 0.6), (100.0, 0.6)], 0.5).is_err());
}

#[test]
fn interpolated_call_prices_obey_convexity_between_nodes() {
    let smile = VolSmile::new(market(), &[(80.0, 0.4), (100.0, 0.4), (120.0, 0.4)], 5.0).expect("smile");
    let prices: Vec<_> = (80..=120).map(|strike| smile.call_price(f64::from(strike)).expect("price").amount()).collect();
    for window in prices.windows(3) {
        assert!(window[0] - 2.0 * window[1] + window[2] >= -1e-10);
        assert!(window[1] <= window[0] + 1e-10);
    }
}
