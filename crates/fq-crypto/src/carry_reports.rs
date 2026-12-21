use approx::assert_abs_diff_eq;
use fq_crypto::{
    Asset, AssetPair, CarryFactors, CashAndCarry, ContractKind, ContractSpec, ExecutionCosts, FundingRate, FundingRateSource, Money, Payoff, SpotQuote,
    StrategyCosts,
};

const NOW: u64 = 1_797_638_400_000;
const HALF_YEAR: u64 = 365 * 86_400_000 / 2;
const EIGHT_HOURS: u64 = 8 * 3_600_000;

fn pair(quote: &str) -> AssetPair {
    AssetPair::new(Asset::new("BTC").expect("asset"), Asset::new(quote).expect("asset")).expect("pair")
}

fn position(kind: ContractKind) -> CashAndCarry {
    let spot = SpotQuote::new(pair("USD"), 100.0, NOW).expect("spot");
    let hedge = ContractSpec::new("paper:BTCUSD", 3, pair("USD"), kind, Payoff::Linear, 0.1).expect("contract");
    CashAndCarry::new(spot, hedge, 105.0, NOW, 2.0).expect("position")
}

fn funding(rate: f64) -> FundingRate {
    FundingRate::new(rate, EIGHT_HOURS, FundingRateSource::Forecast, NOW).expect("funding")
}

#[test]
fn dated_net_carry_matches_a_hand_calculated_cashflow_ledger() {
    let expiry = NOW + HALF_YEAR;
    let position = position(ContractKind::DatedFuture { expiry_unix_ms: expiry });
    let carry = CarryFactors::new(pair("USD"), NOW, expiry, 1.0, 1.0 / 1.025).expect("carry");
    let fee = ExecutionCosts::new(10.0, 0.0, 0.0).expect("cost");
    let costs = StrategyCosts { spot_entry: fee, spot_exit: fee, hedge_entry: fee, hedge_exit: fee };
    let report = position.dated_report(&carry, costs, 90.0).expect("report");
    assert_abs_diff_eq!(report.signed_hedge_contracts, -20.0, epsilon = 1e-12);
    assert_abs_diff_eq!(report.spot_and_yield_pnl.amount(), -20.0, epsilon = 1e-12);
    assert_abs_diff_eq!(report.hedge_pnl.amount(), 30.0, epsilon = 1e-12);
    assert_abs_diff_eq!(report.gross_pnl.amount(), 10.0, epsilon = 1e-12);
    assert_abs_diff_eq!(report.entry_costs.amount(), 0.41, epsilon = 1e-12);
    assert_abs_diff_eq!(report.exit_costs.amount(), 0.36, epsilon = 1e-12);
    assert_abs_diff_eq!(report.financed_principal.amount(), 200.41, epsilon = 1e-12);
    assert_abs_diff_eq!(report.financing_cost.amount(), 5.01025, epsilon = 1e-10);
    assert_abs_diff_eq!(report.net_pnl.amount(), 4.21975, epsilon = 1e-10);
    assert_abs_diff_eq!(report.simple_annualized_net_return, 4.21975 / 200.41 * 2.0, epsilon = 1e-12);
    assert_eq!(report.net_pnl.currency().code(), "USD");
    assert_eq!(report.specification_version, 3);
    assert_eq!(report.model_version, 1);
}

#[test]
fn deterministic_base_yield_changes_the_required_hedge() {
    let expiry = NOW + HALF_YEAR;
    let carry = CarryFactors::new(pair("USD"), NOW, expiry, 0.8, 1.0 / 1.025).expect("carry");
    let spot = SpotQuote::new(pair("USD"), 100.0, NOW).expect("spot");
    let hedge = ContractSpec::new("paper:future", 1, pair("USD"), ContractKind::DatedFuture { expiry_unix_ms: expiry }, Payoff::Linear, 0.1).expect("hedge");
    let position = CashAndCarry::new(spot.clone(), hedge, carry.forward_price(&spot).expect("forward"), NOW, 2.0).expect("position");
    let report = position.dated_report(&carry, StrategyCosts::default(), 90.0).expect("report");
    assert_abs_diff_eq!(report.base_units_at_exit, 2.5, epsilon = 1e-12);
    assert_abs_diff_eq!(report.signed_hedge_contracts, -25.0, epsilon = 1e-12);
    assert_abs_diff_eq!(report.net_pnl.amount(), 0.0, epsilon = 1e-10);
}

#[test]
fn funding_income_can_be_overwhelmed_by_basis_widening() {
    let position = position(ContractKind::Perpetual);
    let carry = CarryFactors::new(pair("USD"), NOW, NOW + EIGHT_HOURS, 1.0, 1.0).expect("carry");
    let report = position.perpetual_report(&carry, StrategyCosts::default(), 100.0, 115.0, funding(0.001), 105.0).expect("report");
    assert_abs_diff_eq!(report.funding_cashflow.amount(), 0.21, epsilon = 1e-12);
    assert_abs_diff_eq!(report.hedge_pnl.amount(), -20.0, epsilon = 1e-12);
    assert_abs_diff_eq!(report.net_pnl.amount(), -19.79, epsilon = 1e-12);
    assert_eq!(report.funding_assumption.expect("rate").source(), FundingRateSource::Forecast);
}

#[test]
fn negative_funding_is_a_cost_to_the_short_perpetual() {
    let position = position(ContractKind::Perpetual);
    let carry = CarryFactors::new(pair("USD"), NOW, NOW + EIGHT_HOURS, 1.0, 1.0).expect("carry");
    let report = position.perpetual_report(&carry, StrategyCosts::default(), 100.0, 105.0, funding(-0.001), 105.0).expect("report");
    assert_abs_diff_eq!(report.net_pnl.amount(), -0.21, epsilon = 1e-12);
}

#[test]
fn costs_apply_to_both_sides_and_validate_inputs() {
    let costs = ExecutionCosts::new(10.0, 2.0, 3.0).expect("costs");
    for sign in [-1.0, 1.0] {
        let notional = Money::new(sign * 100.0, Asset::new("USDC").expect("asset")).expect("money");
        let cost = costs.charge(&notional).expect("charge");
        assert_abs_diff_eq!(cost.amount(), 0.15, epsilon = 1e-12);
        assert_eq!(cost.currency().code(), "USDC");
    }
    for bad in [-1.0, f64::NAN, f64::INFINITY] {
        assert!(ExecutionCosts::new(bad, 0.0, 0.0).is_err());
        assert!(ExecutionCosts::new(0.0, bad, 0.0).is_err());
        assert!(ExecutionCosts::new(0.0, 0.0, bad).is_err());
    }
    assert!(ExecutionCosts::new(f64::MAX, f64::MAX, 0.0).is_err());
}

#[test]
fn inverse_hedges_and_mismatched_snapshots_are_rejected() {
    let spot = SpotQuote::new(pair("USD"), 100.0, NOW).expect("spot");
    let inverse = ContractSpec::new("inverse", 1, pair("USD"), ContractKind::Perpetual, Payoff::Inverse, 10.0).expect("hedge");
    assert!(CashAndCarry::new(spot.clone(), inverse, 100.0, NOW, 1.0).is_err());
    let linear = ContractSpec::new("linear", 1, pair("USD"), ContractKind::Perpetual, Payoff::Linear, 0.1).expect("hedge");
    assert!(CashAndCarry::new(spot.clone(), linear.clone(), 100.0, NOW + 1, 1.0).is_err());
    assert!(CashAndCarry::new(spot.clone(), linear.clone(), 100.0, NOW, 0.0).is_err());
    let usdc = SpotQuote::new(pair("USDC"), 100.0, NOW).expect("spot");
    assert!(CashAndCarry::new(usdc, linear, 100.0, NOW, 1.0).is_err());
}

#[test]
fn report_horizons_products_and_funding_times_are_checked() {
    let dated = position(ContractKind::DatedFuture { expiry_unix_ms: NOW + HALF_YEAR });
    let carry = CarryFactors::new(pair("USD"), NOW, NOW + EIGHT_HOURS, 1.0, 1.0).expect("carry");
    assert!(dated.dated_report(&carry, StrategyCosts::default(), 100.0).is_err());
    assert!(dated.perpetual_report(&carry, StrategyCosts::default(), 100.0, 100.0, funding(0.001), 100.0).is_err());
    let perp = position(ContractKind::Perpetual);
    assert!(perp.dated_report(&carry, StrategyCosts::default(), 100.0).is_err());
    let stale = FundingRate::new(0.001, EIGHT_HOURS, FundingRateSource::Forecast, NOW - 1).expect("funding");
    assert!(perp.perpetual_report(&carry, StrategyCosts::default(), 100.0, 100.0, stale, 100.0).is_err());
    let wrong_pair = CarryFactors::new(pair("USDC"), NOW, NOW + EIGHT_HOURS, 1.0, 1.0).expect("carry");
    assert!(perp.perpetual_report(&wrong_pair, StrategyCosts::default(), 100.0, 100.0, funding(0.001), 100.0).is_err());
}

#[test]
fn invalid_exit_prices_and_numeric_failures_are_rejected() {
    let perp = position(ContractKind::Perpetual);
    let carry = CarryFactors::new(pair("USD"), NOW, NOW + EIGHT_HOURS, 1.0, 1.0).expect("carry");
    for price in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(perp.perpetual_report(&carry, StrategyCosts::default(), price, 105.0, funding(0.001), 105.0).is_err());
        assert!(perp.perpetual_report(&carry, StrategyCosts::default(), 100.0, price, funding(0.001), 105.0).is_err());
    }
    let extreme = CarryFactors::new(pair("USD"), NOW, NOW + EIGHT_HOURS, f64::MIN_POSITIVE, 1.0).expect("carry");
    assert!(perp.perpetual_report(&extreme, StrategyCosts::default(), 100.0, 100.0, funding(0.001), 100.0).is_err());
}
