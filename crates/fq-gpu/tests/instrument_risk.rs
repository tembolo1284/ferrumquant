#![cfg(feature = "instruments")]

use fq_core::{math::OptionType, time::Date};
use fq_fx::{CurrencyPair, FxMarket, FxVanilla};
use fq_gpu::instrument_risk::{InstrumentMeasure, InstrumentRiskRequest};
use fq_gpu::instruments::PreparedOption;
use fq_gpu::risk::{Measure, RiskRequest};
use fq_gpu::{Backend, McConfig, Pricer, Settings};
use fq_rates::curve::DiscountCurve;

fn snapshot(position: f64, year: i32) -> PreparedOption {
    let day = Date::from_ymd(year, 11, 9).expect("valuation date");
    let end = Date::from_ymd(2040, 1, 1).expect("curve end");
    let pair: CurrencyPair = "EURUSD".parse().expect("pair");

    let market = FxMarket::new(
        pair,
        day,
        1.175,
        DiscountCurve::flat(day, 0.02, end).expect("domestic curve"),
        DiscountCurve::flat(day, -0.01, end).expect("foreign curve"),
    )
    .expect("FX market");

    let o = FxVanilla::new(
        pair,
        OptionType::Put,
        1.19,
        Date::from_ymd(2027, 5, 10).expect("expiry"),
        Date::from_ymd(2027, 5, 12).expect("delivery"),
        1e6,
    )
    .expect("FX option");

    PreparedOption::fx_with_vol(&o, &market, 0.12, position)
        .expect("prepare snapshot")
}

fn check(backend: Backend) {
    let o = snapshot(-2.0, 2026);
    let mut p = Pricer::new(Settings { backend, ..Default::default() })
        .expect("create pricer");
    let cfg = McConfig::default();

    let measures = [
        InstrumentMeasure::Forward(Measure::Vega { bump: 0.001 }),
        InstrumentMeasure::FrozenCarrySpotDelta { spot_bump: 0.001 },
    ];
    let requests = measures.map(|measure| InstrumentRiskRequest {
        instrument: o.clone(),
        measure,
    });

    let rows = p.risk_instruments(&requests, cfg).expect("instrument risk");
    let carry = o.model().forward / 1.175;
    let raw = [
        RiskRequest {
            option: o.model(),
            measure: Measure::Vega { bump: 0.001 },
        },
        RiskRequest {
            option: o.model(),
            measure: Measure::ForwardDelta { bump: 0.001 * carry },
        },
    ];
    let direct = p.risk_batch(&raw, cfg).expect("direct risk");

    for ((row, unit), factor) in rows.iter().zip(direct).zip([1.0, carry]) {
        exact(row.per_unit.value, unit.value * factor);
        exact(row.quote.value, row.per_unit.value * o.quantity());
        exact(
            row.quote.standard_error,
            row.per_unit.standard_error * o.quantity().abs(),
        );

        if backend == Backend::Cuda {
            assert_eq!(row.per_unit.actual, fq_gpu::Execution::Cuda);
            assert_eq!(row.per_unit.fallback, None);
        }
    }

    assert!(rows[0].quote.value < 0.0);

    let mixed = [
        requests[0].clone(),
        InstrumentRiskRequest {
            instrument: snapshot(1.0, 2025),
            measure: measures[0],
        },
    ];
    assert!(p.risk_instruments(&mixed, cfg).is_err());

    let zero = InstrumentRiskRequest {
        instrument: snapshot(0.0, 2026),
        measure: measures[0],
    };
    let row = p.risk_instruments(&[zero], cfg).expect("zero position").remove(0);
    exact(row.quote.value, 0.0);
    exact(row.quote.standard_error, 0.0);

    p.close().expect("cleanup");
}

#[test]
fn rust_instrument_risk_units_and_scaling() {
    check(Backend::RustCpu);
}

#[cfg(feature = "native")]
#[test]
fn native_instrument_risk_units_and_scaling() {
    check(Backend::NativeCpu);
}

#[cfg(feature = "native")]
#[test]
#[ignore = "requires CUDA-enabled Phase 9D cuPricer and working GPU"]
fn cuda_instrument_risk_units_and_scaling() {
    check(Backend::Cuda);
}

// Replay, scaling and zero-shock tests require exact floating-point equality.
#[allow(clippy::float_cmp)]
fn exact(a: f64, b: f64) {
    assert_eq!(a, b);
}
