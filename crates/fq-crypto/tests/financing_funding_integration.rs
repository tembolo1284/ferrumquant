use approx::assert_abs_diff_eq;
use fq_crypto::*;

const NOW: u64 = 1_797_638_400_000;
const HOUR: u64 = 3_600_000;
const YEAR: u64 = 365 * 86_400_000;

fn pair() -> AssetPair {
    AssetPair::new(Asset::new("BTC").expect("asset"), Asset::new("USD").expect("asset")).expect("pair")
}

#[test]
fn discrete_and_constant_accrual_agree_only_for_matching_full_intervals() {
    for payoff in [Payoff::Linear, Payoff::Inverse] {
        let spec = ContractSpec::new("paper:perp", 1, pair(), ContractKind::Perpetual, payoff, 10.0).expect("contract");
        let rate = FundingRate::new(0.0001, 8 * HOUR, FundingRateSource::Forecast, NOW).expect("rate");
        let events =
            [8, 16, 24].into_iter().map(|hour| FundingEvent::new(format!("event:{hour}"), NOW + hour * HOUR, rate, -2.0, 60_000.0).expect("event")).collect();
        let schedule = FundingSchedule::new(spec.clone(), NOW, events).expect("schedule");
        let discrete: f64 = schedule.cashflows(NOW, NOW + 24 * HOUR).expect("flows").iter().map(|f| f.amount.amount()).sum();
        let constant = rate.accrue_constant(&spec, -2.0, 60_000.0, 24 * HOUR).expect("accrual");
        assert_abs_diff_eq!(discrete, constant.amount(), epsilon = 1e-12);
        assert!(schedule.cashflows(NOW, NOW + 4 * HOUR).expect("no event").is_empty());
        assert!(rate.accrue_constant(&spec, -2.0, 60_000.0, 4 * HOUR).expect("accrual").amount() > 0.0);
    }
}

#[test]
fn financed_forward_and_existing_carry_report_share_the_same_economics() {
    let expiry = NOW + YEAR / 4;
    let curve = |id, currency, annual_rate| {
        FinancingCurve::new(id, currency, NOW, RateConvention::Continuous, vec![RateNode { maturity_unix_ms: expiry, annual_rate }])
    };
    let base = curve("paper:BTC:lend", pair().base().clone(), 0.02).expect("curve");
    let quote = curve("paper:USD:borrow", pair().quote().clone(), 0.08).expect("curve");
    let spot = SpotQuote::new(pair(), 60_000.0, NOW).expect("spot");
    let factors = financed_carry(&spot, expiry, &base, &quote).expect("carry");
    let future = ContractSpec::new("paper:future", 1, pair(), ContractKind::DatedFuture { expiry_unix_ms: expiry }, Payoff::Linear, 0.01).expect("contract");
    let strategy = CashAndCarry::new(spot.clone(), future, factors.forward_price(&spot).expect("forward"), NOW, 0.25).expect("strategy");
    for settlement in [42_000.0, 60_000.0, 90_000.0] {
        let report = strategy.dated_report(&factors, StrategyCosts::default(), settlement).expect("report");
        let charge = quote.interest(&report.financed_principal, NOW, expiry).expect("interest");
        assert_abs_diff_eq!(report.financing_cost.amount(), charge.amount(), epsilon = 1e-9);
        assert_abs_diff_eq!(report.net_pnl.amount(), 0.0, epsilon = 1e-9);
    }
}

#[test]
fn funding_reports_are_repeatable_and_do_not_modify_inputs() {
    let contract = ContractSpec::new("paper:perp", 1, pair(), ContractKind::Perpetual, Payoff::Linear, 1.0).expect("contract");
    let rate = FundingRate::new(0.001, HOUR, FundingRateSource::Forecast, NOW).expect("rate");
    let event = FundingEvent::new("one", NOW + HOUR, rate, -1.0, 100.0).expect("event");
    let schedule = FundingSchedule::new(contract, NOW, vec![event]).expect("schedule");
    let curve = FinancingCurve::new(
        "paper:USD",
        pair().quote().clone(),
        NOW,
        RateConvention::Continuous,
        vec![RateNode { maturity_unix_ms: NOW + HOUR, annual_rate: 0.05 }],
    )
    .expect("curve");
    let original = (schedule.clone(), curve.clone());
    let first = value_funding(&schedule, &curve, NOW, NOW + HOUR).expect("report");
    assert_eq!(first, value_funding(&schedule, &curve, NOW, NOW + HOUR).expect("repeat"));
    assert_eq!((schedule, curve), original);
    fn shareable<T: Send + Sync>() {}
    shareable::<FinancingCurve>();
    shareable::<FundingSchedule>();
    shareable::<FundingReport>();
}
