//! European lognormal forward pricing, with an optional cuPricer backend.
//! Existing ferrumquant analytical and instrument APIs are unchanged.
use fq_core::math::{OptionType, Xoshiro256StarStar, black76};
#[cfg(feature = "native")]
use std::mem::size_of;
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    RustCpu,
    NativeCpu,
    Cuda,
    Auto,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Execution {
    RustCpu,
    NativeCpu,
    Cuda,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rng {
    Xoshiro256,
    Random123Philox,
    CurandPhilox,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fallback {
    NativeFeatureDisabled,
    NativeInitialization(i32),
}

#[derive(Debug, Clone, PartialEq, Error)]
pub enum Error {
    #[error("invalid execution request: {0}")]
    Invalid(&'static str),
    #[error("enable fq-gpu's native feature for this backend")]
    NativeFeatureDisabled,
    #[error("cuPricer status {code}: {message}")]
    Native { code: i32, message: String },
    #[error("non-finite simulation or statistics")]
    Numerical,
    #[error("invalid native result metadata")]
    Protocol,
}

#[derive(Debug, Clone, Copy)]
pub struct Settings {
    pub backend: Backend,
    pub workers: u32,
    pub device_index: i32,
}

impl Default for Settings {
    fn default() -> Self {
        Self { backend: Backend::Auto, workers: 4, device_index: 0 }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct McConfig {
    pub payoff_paths: u64,
    pub seed: u64,
    pub antithetic: bool,
}

impl Default for McConfig {
    fn default() -> Self {
        Self { payoff_paths: 131072, seed: 43, antithetic: true }
    }
}

impl McConfig {
    fn observations(self) -> Result<u64, Error> {
        if self.payoff_paths > (1 << 26) || self.payoff_paths < if self.antithetic { 4 } else { 2 } || (self.antithetic && self.payoff_paths % 2 != 0) {
            return Err(Error::Invalid("payoff paths or antithetic pairing"));
        }
        Ok(self.payoff_paths / if self.antithetic { 2 } else { 1 })
    }
}

#[derive(Debug, Clone, Copy)]
pub struct EuropeanForward {
    pub forward: f64,
    pub strike: f64,
    pub discount: f64,
    pub volatility: f64,
    pub expiry: f64,
    pub kind: OptionType,
}

impl EuropeanForward {
    fn validate(self) -> Result<(), Error> {
        if [self.forward, self.strike, self.discount, self.volatility, self.expiry].iter().any(|x| !x.is_finite())
            || self.forward <= 0.0
            || self.strike <= 0.0
            || self.discount <= 0.0
            || self.volatility < 0.0
            || self.expiry < 0.0
        {
            return Err(Error::Invalid("European lognormal forward inputs"));
        }
        Ok(())
    }

    pub fn analytic_price(self) -> Result<f64, Error> {
        self.validate()?;
        let value = self.discount * black76(self.kind, self.forward, self.strike, self.volatility, self.expiry).map_err(|_| Error::Numerical)?.price;

        if value.is_finite() { Ok(value) } else { Err(Error::Numerical) }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Estimate {
    pub price: f64,
    pub standard_error: f64,
    pub observations: u64,
    pub payoff_paths: u64,
    pub requested: Backend,
    pub actual: Execution,
    pub rng: Rng,
    pub fallback: Option<Fallback>,
}

#[derive(Debug)]
enum Engine {
    Rust,
    #[cfg(feature = "native")]
    Native(fq_cupricer_sys::Context),
}

/// Reuse one pricer per caller. Native-feature pricers are neither Send nor Sync.
#[derive(Debug)]
pub struct Pricer {
    engine: Engine,
    requested: Backend,
}

impl Pricer {
    pub fn new(settings: Settings) -> Result<Self, Error> {
        if settings.workers > 1024 || settings.device_index < 0 {
            return Err(Error::Invalid("workers or device index"));
        }

        if settings.backend == Backend::RustCpu {
            return Ok(Self { engine: Engine::Rust, requested: settings.backend });
        }

        #[cfg(feature = "native")]
        {
            let backend = match settings.backend {
                Backend::NativeCpu => fq_cupricer_sys::CPU,
                Backend::Cuda => fq_cupricer_sys::CUDA,
                Backend::Auto => fq_cupricer_sys::AUTO,
                Backend::RustCpu => unreachable!(),
            };

            let context = fq_cupricer_sys::Context::create(backend, settings.workers, settings.device_index).map_err(native_error)?;

            Ok(Self { engine: Engine::Native(context), requested: settings.backend })
        }

        #[cfg(not(feature = "native"))]
        {
            if settings.backend == Backend::Auto { Ok(Self { engine: Engine::Rust, requested: settings.backend }) } else { Err(Error::NativeFeatureDisabled) }
        }
    }

    pub fn price_batch(&mut self, options: &[EuropeanForward], config: McConfig) -> Result<Vec<Estimate>, Error> {
        if options.is_empty() || options.len() > 256 {
            return Err(Error::Invalid("batch size must be 1..256"));
        }

        let observations = config.observations()?;
        for o in options {
            o.validate()?;
        }

        match &mut self.engine {
            Engine::Rust => rust_batch(options, config, observations, self.requested),

            #[cfg(feature = "native")]
            Engine::Native(context) => {
                let input: Vec<_> = options
                    .iter()
                    .map(|o| fq_cupricer_sys::European {
                        size: size_of::<fq_cupricer_sys::European>() as u32,
                        version: 1,
                        forward: o.forward,
                        strike: o.strike,
                        discount: o.discount,
                        volatility: o.volatility,
                        expiry: o.expiry,
                        kind: match o.kind {
                            OptionType::Call => 0,
                            OptionType::Put => 1,
                        },
                        reserved: 0,
                    })
                    .collect();

                let config_native = fq_cupricer_sys::Config::new(config.payoff_paths, config.seed, config.antithetic);

                context
                    .price(&input, config_native)
                    .map_err(native_error)?
                    .into_iter()
                    .map(|r| {
                        let expected = match self.requested {
                            Backend::NativeCpu => 0,
                            Backend::Cuda => 1,
                            Backend::Auto => 2,
                            Backend::RustCpu => return Err(Error::Protocol),
                        };

                        if r.requested != expected
                            || r.observations != observations
                            || r.paths != config.payoff_paths
                            || !r.price.is_finite()
                            || r.price < 0.0
                            || !r.standard_error.is_finite()
                            || r.standard_error < 0.0
                            || r.fallback < 0
                            || (r.fallback != 0 && (self.requested != Backend::Auto || r.actual != 0))
                        {
                            return Err(Error::Protocol);
                        }

                        let (actual, rng) = match r.actual {
                            0 => (Execution::NativeCpu, Rng::Random123Philox),
                            1 => (Execution::Cuda, Rng::CurandPhilox),
                            _ => return Err(Error::Protocol),
                        };

                        if (self.requested == Backend::NativeCpu && actual != Execution::NativeCpu)
                            || (self.requested == Backend::Cuda && actual != Execution::Cuda)
                        {
                            return Err(Error::Protocol);
                        }

                        Ok(Estimate {
                            price: r.price,
                            standard_error: r.standard_error,
                            observations,
                            payoff_paths: config.payoff_paths,
                            requested: self.requested,
                            actual,
                            rng,
                            fallback: if r.fallback == 0 { None } else { Some(Fallback::NativeInitialization(r.fallback)) },
                        })
                    })
                    .collect()
            }
        }
    }

    pub fn close(self) -> Result<(), Error> {
        match self.engine {
            Engine::Rust => Ok(()),
            #[cfg(feature = "native")]
            Engine::Native(context) => context.close().map_err(native_error),
        }
    }
}

#[cfg(feature = "native")]
fn native_error(e: fq_cupricer_sys::Error) -> Error {
    Error::Native { code: e.code, message: e.message }
}

#[derive(Debug, Default, Clone, Copy)]
struct Moments {
    n: u64,
    mean: f64,
    m2: f64,
}

impl Moments {
    fn add(&mut self, value: f64) {
        self.n += 1;
        let d = value - self.mean;
        self.mean += d / self.n as f64;
        self.m2 += d * (value - self.mean);
    }

    fn se(self) -> f64 {
        (self.m2.max(0.0) / (self.n - 1) as f64 / self.n as f64).sqrt()
    }
}

fn rust_batch(options: &[EuropeanForward], config: McConfig, n: u64, requested: Backend) -> Result<Vec<Estimate>, Error> {
    let mut rng = Xoshiro256StarStar::seed_from_u64(config.seed);
    let mut stats = vec![Moments::default(); options.len()];
    let stochastic = options.iter().any(|o| o.volatility > 0.0 && o.expiry > 0.0);

    for _ in 0..n {
        let z = if stochastic { rng.next_gaussian() } else { 0.0 };

        for (o, m) in options.iter().zip(&mut stats) {
            let v = o.volatility * o.expiry.sqrt();
            let drift = -0.5 * v * v;

            if !v.is_finite() || !drift.is_finite() {
                return Err(Error::Numerical);
            }

            let a = if v <= 0.0 { o.forward } else { o.forward * (drift + v * z).exp() };

            let b = if config.antithetic && v > 0.0 { o.forward * (drift - v * z).exp() } else { a };

            if !a.is_finite() || !b.is_finite() {
                return Err(Error::Numerical);
            }

            let payoff = |f: f64| (o.kind.sign() * (f - o.strike)).max(0.0);
            let value = o.discount * if config.antithetic { 0.5 * payoff(a) + 0.5 * payoff(b) } else { payoff(a) };

            if !value.is_finite() {
                return Err(Error::Numerical);
            }

            m.add(value);
        }
    }

    stats
        .into_iter()
        .map(|m| {
            let se = m.se();
            if !m.mean.is_finite() || !m.m2.is_finite() || !se.is_finite() {
                return Err(Error::Numerical);
            }

            Ok(Estimate {
                price: m.mean,
                standard_error: se,
                observations: n,
                payoff_paths: config.payoff_paths,
                requested,
                actual: Execution::RustCpu,
                rng: Rng::Xoshiro256,
                fallback: if requested == Backend::Auto { Some(Fallback::NativeFeatureDisabled) } else { None },
            })
        })
        .collect()
}

#[cfg(feature = "instruments")]
pub mod instruments;

#[cfg(feature = "instruments")]
pub mod instrument_risk;
pub mod risk;
