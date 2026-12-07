use fq_core::math::OptionType;
#[cfg(not(feature = "native"))]
use fq_gpu::Fallback;
use fq_gpu::{Backend, Error, EuropeanForward, Execution, McConfig, Pricer, Rng, Settings};

fn option(kind: OptionType) -> EuropeanForward {
    EuropeanForward { forward: 100.0, strike: 100.0, discount: 0.95, volatility: 0.2, expiry: 1.0, kind }
}

fn pricer(backend: Backend) -> Pricer {
    Pricer::new(Settings { backend, ..Settings::default() }).expect("create pricer")
}

fn check(backend: Backend) {
    let mut p = pricer(backend);
    let options = [option(OptionType::Call), option(OptionType::Put)];
    let cfg = McConfig::default();
    let first = p.price_batch(&options, cfg).expect("price");
    let again = p.price_batch(&options, cfg).expect("repeat");

    for ((o, a), b) in options.iter().zip(&first).zip(&again) {
        assert!((a.price - o.analytic_price().expect("Black reference")).abs() <= 6.0 * a.standard_error + 1e-10);
        assert_eq!(a.price.to_bits(), b.price.to_bits());
        assert_eq!(a.standard_error.to_bits(), b.standard_error.to_bits());
        assert_eq!(a.observations, cfg.payoff_paths / 2);
        assert_eq!(a.requested, backend);
    }

    p.close().expect("explicit close");
}

#[test]
fn rust_black_reference_and_repeatability() {
    check(Backend::RustCpu);
}

#[test]
fn deterministic_limits_scaling_and_unpaired_counts() {
    let mut p = pricer(Backend::RustCpu);
    let mut o = option(OptionType::Call);
    o.forward = 110.0;
    o.volatility = 0.0;
    let mut cfg = McConfig { payoff_paths: 1024, ..McConfig::default() };

    let r = p.price_batch(&[o], cfg).expect("deterministic")[0];
    assert!((r.price - 9.5).abs() < 1e-12);
    assert!(r.standard_error <= 0.0);

    o.volatility = 0.2;
    o.expiry = 0.0;
    assert!((p.price_batch(&[o], cfg).expect("expiry")[0].price - 9.5).abs() < 1e-12);

    o.expiry = 1.0;
    cfg.antithetic = false;
    let a = p.price_batch(&[o], cfg).expect("unpaired")[0];
    o.discount *= 2.0;
    let b = p.price_batch(&[o], cfg).expect("scaled")[0];

    assert_eq!(a.observations, cfg.payoff_paths);
    assert!((b.price - 2.0 * a.price).abs() < 1e-12);
    assert!((b.standard_error - 2.0 * a.standard_error).abs() < 1e-12);
}

#[test]
fn malformed_requests_fail_without_poisoning_pricer() {
    let mut p = pricer(Backend::RustCpu);
    let o = option(OptionType::Put);

    assert!(p.price_batch(&[], McConfig::default()).is_err());
    assert!(p.price_batch(&[o], McConfig { payoff_paths: 3, ..McConfig::default() }).is_err());

    let mut bad = o;
    bad.forward = f64::NAN;
    assert!(p.price_batch(&[o, bad], McConfig::default()).is_err());

    bad = o;
    bad.volatility = f64::MAX;
    assert_eq!(p.price_batch(&[bad], McConfig { payoff_paths: 4, ..McConfig::default() }).expect_err("overflow"), Error::Numerical);

    let small = McConfig { payoff_paths: 4, ..McConfig::default() };
    assert!(p.price_batch(&[o; 256], small).is_ok());
    assert!(p.price_batch(&[o; 257], small).is_err());
    assert!(p.price_batch(&[o], small).is_ok());
}

#[test]
fn common_shocks_do_not_make_independent_portfolio_errors() {
    let mut p = pricer(Backend::RustCpu);
    let o = option(OptionType::Call);
    let rows = p.price_batch(&[o, o], McConfig::default()).expect("duplicates");

    assert_eq!(rows[0].price.to_bits(), rows[1].price.to_bits());
    assert_eq!(rows[0].standard_error.to_bits(), rows[1].standard_error.to_bits());
}

#[cfg(not(feature = "native"))]
#[test]
fn no_native_dependency_and_visible_auto_fallback() {
    assert!(matches!(Pricer::new(Settings { backend: Backend::Cuda, ..Settings::default() }), Err(Error::NativeFeatureDisabled)));
    assert!(matches!(Pricer::new(Settings { backend: Backend::NativeCpu, ..Settings::default() }), Err(Error::NativeFeatureDisabled)));

    let mut p = pricer(Backend::Auto);
    let r = p.price_batch(&[option(OptionType::Call)], McConfig::default()).expect("fallback")[0];

    assert_eq!(r.actual, Execution::RustCpu);
    assert_eq!(r.rng, Rng::Xoshiro256);
    assert_eq!(r.fallback, Some(Fallback::NativeFeatureDisabled));
}

#[cfg(feature = "native")]
#[test]
fn native_cpu_matches_rust_statistically_and_black() {
    check(Backend::NativeCpu);
    let mut native = pricer(Backend::NativeCpu);
    let mut rust = pricer(Backend::RustCpu);
    let o = option(OptionType::Put);
    let cfg = McConfig::default();

    let a = native.price_batch(&[o], cfg).expect("native")[0];
    let b = rust.price_batch(&[o], cfg).expect("Rust")[0];

    assert_eq!(a.actual, Execution::NativeCpu);
    assert_eq!(a.rng, Rng::Random123Philox);
    assert_eq!(a.fallback, None);
    assert!((a.price - b.price).abs() < 6.0 * a.standard_error.hypot(b.standard_error));

    let mut automatic = pricer(Backend::Auto);
    let a = automatic.price_batch(&[o], cfg).expect("auto")[0];
    assert!(matches!(a.actual, Execution::NativeCpu | Execution::Cuda));
}

#[cfg(feature = "native")]
#[test]
#[ignore = "requires a CUDA-enabled cuPricer library and working NVIDIA GPU"]
fn cuda_reference_and_explicit_backend() {
    check(Backend::Cuda);
    let mut gpu = pricer(Backend::Cuda);
    let r = gpu.price_batch(&[option(OptionType::Call)], McConfig::default()).expect("CUDA")[0];

    assert_eq!(r.actual, Execution::Cuda);
    assert_eq!(r.rng, Rng::CurandPhilox);
    assert_eq!(r.fallback, None);

    let mut bad = option(OptionType::Call);
    bad.volatility = 1e200;
    assert!(matches!(gpu.price_batch(&[bad], McConfig { payoff_paths: 4, ..McConfig::default() }), Err(Error::Native { code: 6, .. })));
    assert!(gpu.price_batch(&[option(OptionType::Put)], McConfig::default()).is_ok());
}

#[cfg(feature = "native")]
#[test]
fn native_rejects_nonfinite_transition_coefficients() {
    let mut p = pricer(Backend::NativeCpu);
    let mut o = option(OptionType::Put);
    o.volatility = 1e200;
    let cfg = McConfig { payoff_paths: 4, ..McConfig::default() };

    assert!(matches!(p.price_batch(&[o], cfg), Err(Error::Native { code: 6, .. })));
}
