use approx::assert_abs_diff_eq;
use fq_crypto::*;

const NOW: u64 = 1_797_638_400_000;
const EXPIRY: u64 = NOW + 365 * 86_400_000 / 2;

fn market() -> OptionMarket {
    let pair = AssetPair::new(Asset::new("BTC").expect("asset"), Asset::new("USD").expect("asset")).expect("pair");
    OptionMarket::new(SpotQuote::new(pair.clone(), 100.0, NOW).expect("spot"), CarryFactors::new(pair, NOW, EXPIRY, 0.97, 0.97).expect("carry"))
        .expect("market")
}

fn option(market: &OptionMarket, kind: OptionType, strike: f64) -> EuropeanOption {
    EuropeanOption::new("paper:option", 1, market.spot().pair().clone(), kind, strike, EXPIRY, 0.25).expect("option")
}

#[test]
fn premiums_round_trip_in_both_currencies_and_styles() {
    let market = market();
    for kind in [OptionType::Call, OptionType::Put] {
        for settlement in [OptionSettlement::Quote, OptionSettlement::Base] {
            let option = option(&market, kind, 100.0).with_settlement(settlement);
            for vol in [0.2, 0.6, 1.2] {
                let value = market.value(&option, vol, 1.0).expect("value");
                for premium in [&value.quote_value, &value.settlement_value] {
                    assert_abs_diff_eq!(implied_volatility(&option, &market, premium, 5.0).expect("IV"), vol, epsilon = 1e-9);
                }
            }
        }
    }
}

#[test]
fn intrinsic_price_returns_the_minimum_compatible_volatility() {
    let market = market();
    let option = option(&market, OptionType::Call, 80.0);
    let value = market.value(&option, 0.0, 1.0).expect("intrinsic");
    assert_abs_diff_eq!(implied_volatility(&option, &market, &value.quote_value, 5.0).expect("IV"), 0.0);
}

#[test]
fn impossible_premiums_and_stablecoin_substitution_are_rejected() {
    let market = market();
    let option = option(&market, OptionType::Call, 80.0);
    let usd = market.spot().pair().quote().clone();
    for price in [-1.0, 0.0, 0.25 * 0.97 * 100.0, f64::MAX] {
        assert!(implied_volatility(&option, &market, &Money::new(price, usd.clone()).expect("money"), 5.0).is_err());
    }
    let usdc = Money::new(10.0, Asset::new("USDC").expect("asset")).expect("money");
    assert!(implied_volatility(&option, &market, &usdc, 5.0).is_err());
}

#[test]
fn iv_search_bound_is_explicit_and_not_silently_expanded() {
    let market = market();
    let option = option(&market, OptionType::Call, 100.0);
    let premium = market.value(&option, 0.8, 1.0).expect("value").quote_value;
    for bound in [0.0, -1.0, f64::NAN, f64::INFINITY, 0.05] {
        assert!(implied_volatility(&option, &market, &premium, bound).is_err());
    }
}
