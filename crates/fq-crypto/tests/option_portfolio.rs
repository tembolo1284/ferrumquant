use approx::assert_abs_diff_eq;
use fq_crypto::*;

const NOW: u64 = 1_797_638_400_000;
const EXPIRY: u64 = NOW + 365 * 86_400_000 / 2;

fn market() -> OptionMarket {
    let pair = AssetPair::new(Asset::new("ETH").expect("asset"), Asset::new("USDC").expect("asset")).expect("pair");
    OptionMarket::new(SpotQuote::new(pair.clone(), 100.0, NOW).expect("spot"), CarryFactors::new(pair, NOW, EXPIRY, 1.0, 1.0).expect("carry")).expect("market")
}

fn option(market: &OptionMarket, expiry: u64) -> EuropeanOption {
    EuropeanOption::new("paper:ETH:call", 1, market.spot().pair().clone(), OptionType::Call, 95.0, expiry, 0.5).expect("option")
}

#[test]
fn portfolio_converts_coin_settlement_before_aggregating() {
    let market = market();
    let call = option(&market, EXPIRY);
    let positions = [
        OptionPosition::new(call.clone(), 0.25, 2.0).expect("long"),
        OptionPosition::new(call.with_settlement(OptionSettlement::Base), 0.25, -2.0).expect("short"),
    ];
    let report = value_option_portfolio(&market, &positions).expect("portfolio");
    assert_abs_diff_eq!(report.quote_value.amount(), 0.0, epsilon = 1e-12);
    assert_abs_diff_eq!(report.quote_spot_greeks.delta, 0.0, epsilon = 1e-12);
    assert_abs_diff_eq!(report.quote_spot_greeks.gamma, 0.0, epsilon = 1e-12);
    assert_abs_diff_eq!(report.quote_spot_greeks.vega, 0.0, epsilon = 1e-12);
    assert_eq!(report.quote_value.currency().code(), "USDC");
}

#[test]
fn empty_portfolio_and_reference_position() {
    let market = market();
    assert_abs_diff_eq!(value_option_portfolio(&market, &[]).expect("empty").quote_value.amount(), 0.0);
    let positions = [OptionPosition::new(option(&market, EXPIRY), 0.25, 4.0).expect("position")];
    let report = value_option_portfolio(&market, &positions).expect("portfolio");
    assert_abs_diff_eq!(report.quote_value.amount(), 2.0 * 9.653_359_842, epsilon = 3e-8);
    assert_eq!(report.positions, 1);
}

#[test]
fn portfolio_rejects_mixed_expiry_and_invalid_positions() {
    let market = market();
    let position = OptionPosition::new(option(&market, EXPIRY + 1), 0.5, 1.0).expect("position");
    assert!(value_option_portfolio(&market, &[position]).is_err());
    assert!(OptionPosition::new(option(&market, EXPIRY), f64::NAN, 1.0).is_err());
    assert!(OptionPosition::new(option(&market, EXPIRY), 0.5, f64::INFINITY).is_err());
}
