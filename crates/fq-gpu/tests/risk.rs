use fq_core::math::{OptionType, black76};
use fq_gpu::risk::{Measure, RiskRequest, Scenario};
use fq_gpu::{Backend, EuropeanForward, McConfig, Pricer, Settings};

fn option() -> EuropeanForward {
    EuropeanForward {
        forward: 100.0,
        strike: 100.0,
        discount: 0.95,
        volatility: 0.2,
        expiry: 1.0,
        kind: OptionType::Call,
    }
}

fn exercise(backend: Backend) {
    let o = option();
    let mut p = Pricer::new(Settings { backend, ..Default::default() })
        .expect("create pricer");
    let cfg = McConfig { payoff_paths: 131072, ..Default::default() };

    let measures = [
        Measure::Price,
        Measure::ForwardDelta { bump: 0.5 },
        Measure::ForwardGamma { bump: 1.0 },
        Measure::Vega { bump: 0.002 },
        Measure::ScenarioValue(Scenario {
            forward_shift: -3.0,
            ..Default::default()
        }),
        Measure::ScenarioPnl(Scenario {
            forward_shift: -3.0,
            ..Default::default()
        }),
        Measure::ScenarioPnl(Scenario::default()),
    ];

    let requests: Vec<_> = measures
        .iter()
        .map(|&measure| RiskRequest { option: o, measure })
        .collect();

    let rows = p.risk_batch(&requests, cfg).expect("risk batch");
    let again = p.risk_batch(&requests, cfg).expect("repeat risk batch");

    for ((r, x), repeat) in requests.iter().zip(&rows).zip(again) {
        assert!(
            (x.value - r.analytic_stencil().expect("Black stencil")).abs()
                <= 5.0 * x.standard_error + 1e-9
        );
        exact(x.value, repeat.value);
        exact(x.standard_error, repeat.standard_error);
        assert_eq!(x.observations, cfg.payoff_paths / 2);
        assert_eq!(x.requested, backend);

        if backend == Backend::Cuda {
            assert_eq!(x.actual, fq_gpu::Execution::Cuda);
            assert_eq!(x.fallback, None);
        }
    }

    let legacy = p.price_batch(&[o], cfg).expect("legacy pricing")[0];
    exact(rows[0].value, legacy.price);
    exact(rows[0].standard_error, legacy.standard_error);
    assert!(rows[5].value < 0.0);
    exact(rows[6].value, 0.0);
    exact(rows[6].standard_error, 0.0);

    let mut deterministic = o;
    deterministic.volatility = 0.0;
    deterministic.forward = 120.0;
    let r = RiskRequest {
        option: deterministic,
        measure: Measure::ForwardDelta { bump: 1.0 },
    };

    for (paths, antithetic) in [(4, true), (258, true), (1027, false)] {
        let config = McConfig { payoff_paths: paths, antithetic, ..cfg };
        let x = p.risk_batch(&[r], config).expect("deterministic risk")[0];
        assert!((x.value - 0.95).abs() < 1e-13);
        exact(x.standard_error, 0.0);
    }

    p.close().expect("cleanup");
}

#[test]
fn rust_coupled_risk() {
    exercise(Backend::RustCpu);
}

#[cfg(feature = "native")]
#[test]
fn native_cpu_coupled_risk() {
    exercise(Backend::NativeCpu);
}

#[cfg(feature = "native")]
#[test]
#[ignore = "requires CUDA-enabled Phase 9D cuPricer and a working GPU"]
fn cuda_coupled_risk() {
    exercise(Backend::Cuda);
}

#[test]
fn bump_validation_and_pricer_recovery() {
    let mut p = Pricer::new(Settings {
        backend: Backend::RustCpu,
        ..Default::default()
    })
    .expect("create pricer");

    for measure in [
        Measure::ForwardDelta { bump: 0.0 },
        Measure::ForwardDelta { bump: 1e-30 },
        Measure::ForwardGamma { bump: 100.0 },
        Measure::Vega { bump: 0.3 },
        Measure::ScenarioPnl(Scenario {
            discount_multiplier: -1.0,
            ..Default::default()
        }),
    ] {
        assert!(
            p.risk_batch(
                &[RiskRequest { option: option(), measure }],
                McConfig::default()
            )
            .is_err()
        );
    }

    assert!(p.price_batch(&[option()], McConfig::default()).is_ok());
}

#[test]
fn analytic_bump_convergence_is_separate_from_mc_error() {
    let o = option();
    let b = black76(o.kind, o.forward, o.strike, o.volatility, o.expiry)
        .expect("Black reference");

    let coarse = RiskRequest {
        option: o,
        measure: Measure::ForwardGamma { bump: 2.0 },
    }
    .analytic_stencil()
    .expect("coarse stencil");

    let fine = RiskRequest {
        option: o,
        measure: Measure::ForwardGamma { bump: 1.0 },
    }
    .analytic_stencil()
    .expect("fine stencil");

    assert!(
        (fine - o.discount * b.gamma).abs()
            < (coarse - o.discount * b.gamma).abs()
    );
}

// Replay, scaling and zero-shock tests require exact floating-point equality.
#[allow(clippy::float_cmp)]
fn exact(a: f64, b: f64) {
    assert_eq!(a, b);
}
