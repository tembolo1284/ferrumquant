use approx::{assert_abs_diff_eq, assert_relative_eq};
use fq_crypto::*;

const NOW: u64 = 1_797_638_400_000;
const YEAR: u64 = 365 * 86_400_000;
const EXPIRY: u64 = NOW + YEAR / 2;

fn pair() -> AssetPair {
    AssetPair::new(Asset::new("ETH").expect("asset"), Asset::new("USDC").expect("asset")).expect("pair")
}

fn market(now: u64, base_rate: f64, quote_rate: f64) -> OptionMarket {
    let time = (EXPIRY - now) as f64 / YEAR as f64;
    let factors = CarryFactors::new(pair(), now, EXPIRY, (-base_rate * time).exp(), (-quote_rate * time).exp()).expect("carry");
    OptionMarket::new(SpotQuote::new(pair(), 100.0, now).expect("spot"), factors).expect("market")
}

fn option(kind: OptionType, settlement: OptionSettlement) -> EuropeanOption {
    EuropeanOption::new("paper:ETH:risk", 1, pair(), kind, 100.0, EXPIRY, 0.5).expect("option").with_settlement(settlement)
}

#[test]
fn rate_derivatives_match_independent_repricing_for_both_settlements() {
    let bump = 1e-5;
    for (rb, rq) in [(0.02, 0.05), (-0.01, -0.02), (0.0, 0.0)] {
        for kind in [OptionType::Call, OptionType::Put] {
            for settlement in [OptionSettlement::Quote, OptionSettlement::Base] {
                let option = option(kind, settlement);
                let risk = market(NOW, rb, rq).risk(&option, 0.6, -3.0).expect("risk");
                let base_up = market(NOW, rb + bump, rq).value(&option, 0.6, -3.0).expect("up");
                let base_down = market(NOW, rb - bump, rq).value(&option, 0.6, -3.0).expect("down");
                let quote_up = market(NOW, rb, rq + bump).value(&option, 0.6, -3.0).expect("up");
                let quote_down = market(NOW, rb, rq - bump).value(&option, 0.6, -3.0).expect("down");
                for (greeks, bu, bd, qu, qd) in [
                    (
                        risk.quote_carry_greeks,
                        base_up.quote_value.amount(),
                        base_down.quote_value.amount(),
                        quote_up.quote_value.amount(),
                        quote_down.quote_value.amount(),
                    ),
                    (
                        risk.settlement_carry_greeks,
                        base_up.settlement_value.amount(),
                        base_down.settlement_value.amount(),
                        quote_up.settlement_value.amount(),
                        quote_down.settlement_value.amount(),
                    ),
                ] {
                    assert_abs_diff_eq!(greeks.base_rho, (bu - bd) / (2.0 * bump), epsilon = 2e-7);
                    assert_abs_diff_eq!(greeks.quote_rho, (qu - qd) / (2.0 * bump), epsilon = 2e-7);
                }
            }
        }
    }
}

#[test]
fn elapsed_time_theta_matches_calendar_roll_with_flat_rates_and_fixed_iv() {
    for now in [NOW, EXPIRY - 3_600_000] {
        // Smaller stencil near expiry; all timestamps remain before expiry.
        let step = if now == NOW { 60_000 } else { 1_000 };
        let years = step as f64 / YEAR as f64;
        for kind in [OptionType::Call, OptionType::Put] {
            for settlement in [OptionSettlement::Quote, OptionSettlement::Base] {
                let option = option(kind, settlement);
                let risk = market(now, 0.02, 0.05).risk(&option, 0.6, 3.0).expect("risk");
                let later = market(now + step, 0.02, 0.05).value(&option, 0.6, 3.0).expect("later");
                let earlier = market(now - step, 0.02, 0.05).value(&option, 0.6, 3.0).expect("earlier");
                assert_relative_eq!(
                    risk.quote_carry_greeks.theta_per_year,
                    (later.quote_value.amount() - earlier.quote_value.amount()) / (2.0 * years),
                    epsilon = 2e-6,
                    max_relative = 2e-8
                );
                assert_relative_eq!(
                    risk.settlement_carry_greeks.theta_per_year,
                    (later.settlement_value.amount() - earlier.settlement_value.amount()) / (2.0 * years),
                    epsilon = 2e-6,
                    max_relative = 2e-8
                );
            }
        }
    }
}

#[test]
fn quote_rate_rho_includes_forward_motion() {
    let market = market(NOW, 0.02, 0.05);
    let option = option(OptionType::Call, OptionSettlement::Quote);
    let risk = market.risk(&option, 0.6, 3.0).expect("risk");
    let frozen_forward_discount_rho = -market.time_to_expiry_years() * risk.valuation.quote_value.amount();
    assert!(frozen_forward_discount_rho < 0.0);
    assert!(risk.quote_carry_greeks.quote_rho > 0.0);
    let original = market.value(&option, 0.6, 3.0).expect("value");
    assert_eq!(risk.valuation, original);
}
