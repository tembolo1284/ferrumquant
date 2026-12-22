use approx::assert_abs_diff_eq;
use fq_crypto::*;

const NOW: u64 = 1_797_638_400_000;
const EXPIRY: u64 = NOW + 365 * 86_400_000 / 2;

fn pair() -> AssetPair {
    AssetPair::new(Asset::new("BTC").expect("asset"), Asset::new("USD").expect("asset")).expect("pair")
}
fn market() -> OptionMarket {
    OptionMarket::new(SpotQuote::new(pair(), 100.0, NOW).expect("spot"), CarryFactors::new(pair(), NOW, EXPIRY, 0.97, 0.97).expect("carry")).expect("market")
}
fn option(kind: OptionType, strike: f64) -> EuropeanOption {
    EuropeanOption::new("paper:option", 2, pair(), kind, strike, EXPIRY, 0.5).expect("option")
}

#[test]
fn black_reference_discount_and_signed_multiplier() {
    let value = market().value(&option(OptionType::Call, 95.0), 0.25, 3.0).expect("value");
    assert_abs_diff_eq!(value.quote_value.amount(), 0.97 * 1.5 * 9.653_359_842, epsilon = 2e-8);
    let short = market().value(&option(OptionType::Call, 95.0), 0.25, -6.0).expect("short");
    assert_abs_diff_eq!(short.quote_value.amount(), -2.0 * value.quote_value.amount(), epsilon = 1e-12);
    assert_abs_diff_eq!(short.quote_spot_greeks.vega, -2.0 * value.quote_spot_greeks.vega, epsilon = 1e-12);
    assert_eq!(value.specification_version, 2);
}

#[test]
fn call_put_parity_holds_for_value_and_delta() {
    let market = market();
    let call = market.value(&option(OptionType::Call, 105.0), 0.6, 2.0).expect("call");
    let put = market.value(&option(OptionType::Put, 105.0), 0.6, 2.0).expect("put");
    assert_abs_diff_eq!(call.quote_value.amount() - put.quote_value.amount(), 0.97 * (100.0 - 105.0), epsilon = 1e-12);
    assert_abs_diff_eq!(call.quote_spot_greeks.delta - put.quote_spot_greeks.delta, 0.97, epsilon = 1e-12);
}

#[test]
fn quoted_forward_is_used_without_assuming_a_borrow_rate() {
    let market = OptionMarket::from_forward(SpotQuote::new(pair(), 100.0, NOW).expect("spot"), EXPIRY, 105.0, 0.97).expect("forward market");
    let call = market.value(&option(OptionType::Call, 100.0), 0.6, 2.0).expect("call");
    let put = market.value(&option(OptionType::Put, 100.0), 0.6, 2.0).expect("put");
    assert_abs_diff_eq!(market.forward(), 105.0, epsilon = 1e-12);
    assert_abs_diff_eq!(call.quote_value.amount() - put.quote_value.amount(), 4.85, epsilon = 1e-12);
    for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(OptionMarket::from_forward(SpotQuote::new(pair(), 100.0, NOW).expect("spot"), EXPIRY, bad, 0.97).is_err());
    }
}

#[test]
fn base_settled_expiry_payoffs_use_the_expiry_fixing() {
    let call = EuropeanOption::new("coin:call", 1, pair(), OptionType::Call, 100_000.0, EXPIRY, 1.0).expect("call").with_settlement(OptionSettlement::Base);
    let put = EuropeanOption::new("coin:put", 1, pair(), OptionType::Put, 100_000.0, EXPIRY, 1.0).expect("put").with_settlement(OptionSettlement::Base);
    assert_abs_diff_eq!(call.payoff(125_000.0, 1.0).expect("payoff").amount(), 0.2, epsilon = 1e-12);
    assert_abs_diff_eq!(put.payoff(80_000.0, -2.0).expect("payoff").amount(), -0.5, epsilon = 1e-12);
    assert_eq!(call.payoff(125_000.0, 1.0).expect("payoff").currency().code(), "BTC");
    assert_abs_diff_eq!(call.payoff(90_000.0, 1.0).expect("OTM").amount(), 0.0);
}

#[test]
fn quote_and_base_greeks_match_independent_price_bumps() {
    let market = OptionMarket::new(SpotQuote::new(pair(), 100.0, NOW).expect("spot"), CarryFactors::new(pair(), NOW, EXPIRY, 0.99, 0.97).expect("carry"))
        .expect("market");
    for settlement in [OptionSettlement::Quote, OptionSettlement::Base] {
        let option = option(OptionType::Call, 105.0).with_settlement(settlement);
        let base = market.value(&option, 0.6, -3.0).expect("value");
        let up = market.with_spot(100.01).expect("up").value(&option, 0.6, -3.0).expect("up value");
        let down = market.with_spot(99.99).expect("down").value(&option, 0.6, -3.0).expect("down value");
        let vup = market.value(&option, 0.60001, -3.0).expect("vega up");
        let vdown = market.value(&option, 0.59999, -3.0).expect("vega down");
        for (p, u, d, vu, vd, greeks) in [
            (
                base.quote_value.amount(),
                up.quote_value.amount(),
                down.quote_value.amount(),
                vup.quote_value.amount(),
                vdown.quote_value.amount(),
                base.quote_spot_greeks,
            ),
            (
                base.settlement_value.amount(),
                up.settlement_value.amount(),
                down.settlement_value.amount(),
                vup.settlement_value.amount(),
                vdown.settlement_value.amount(),
                base.settlement_spot_greeks,
            ),
        ] {
            assert_abs_diff_eq!(greeks.delta, (u - d) / 0.02, epsilon = 1e-7);
            assert_abs_diff_eq!(greeks.gamma, (u + d - 2.0 * p) / 0.0001, epsilon = 1e-6);
            assert_abs_diff_eq!(greeks.vega, (vu - vd) / 0.00002, epsilon = 1e-6);
        }
    }
}

#[test]
fn invalid_option_and_market_inputs_are_rejected() {
    for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(EuropeanOption::new("id", 1, pair(), OptionType::Call, bad, EXPIRY, 1.0).is_err());
        assert!(EuropeanOption::new("id", 1, pair(), OptionType::Call, 100.0, EXPIRY, bad).is_err());
    }
    assert!(EuropeanOption::new("bad id", 1, pair(), OptionType::Call, 100.0, EXPIRY, 1.0).is_err());
    assert!(EuropeanOption::new("id", 0, pair(), OptionType::Call, 100.0, EXPIRY, 1.0).is_err());
    assert!(market().value(&option(OptionType::Call, 100.0), -0.1, 1.0).is_err());
    assert!(market().value(&option(OptionType::Call, 100.0), 0.5, f64::INFINITY).is_err());
    assert!(market().value(&option(OptionType::Call, 100.0), 0.5, f64::MAX).is_err());
    let other_expiry = EuropeanOption::new("id", 1, pair(), OptionType::Call, 100.0, EXPIRY + 1, 1.0).expect("option");
    assert!(market().value(&other_expiry, 0.5, 1.0).is_err());
    let other_pair = AssetPair::new(Asset::new("BTC").expect("asset"), Asset::new("USDC").expect("asset")).expect("pair");
    let wrong_currency = EuropeanOption::new("id", 1, other_pair, OptionType::Call, 100.0, EXPIRY, 1.0).expect("option");
    assert!(market().value(&wrong_currency, 0.5, 1.0).is_err());
}

#[test]
fn flat_positions_and_thread_sharing_are_supported() {
    let value = market().value(&option(OptionType::Call, 100.0), 0.5, 0.0).expect("flat");
    assert_abs_diff_eq!(value.quote_value.amount(), 0.0);
    assert_abs_diff_eq!(value.quote_spot_greeks.delta, 0.0);
    fn shareable<T: Send + Sync>() {}
    shareable::<EuropeanOption>();
    shareable::<OptionMarket>();
    shareable::<VolSmile>();
    shareable::<OptionPosition>();
}
