//! Coupled finite differences. Standard errors describe the stencil, not its legs.
use super::*;

/// Absolute forward/volatility shifts and a discount-factor multiplier.
/// Strike, expiry, option kind and instrument payment dates remain fixed.
#[derive(Debug, Clone, Copy)]
pub struct Scenario {
    pub forward_shift: f64,
    pub volatility_shift: f64,
    pub discount_multiplier: f64,
}

impl Default for Scenario {
    fn default() -> Self {
        Self {
            forward_shift: 0.0,
            volatility_shift: 0.0,
            discount_multiplier: 1.0,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum Measure {
    Price,
    ForwardDelta {
        bump: f64,
    },
    ForwardGamma {
        bump: f64,
    },
    /// Derivative per 1.0 decimal volatility; multiply by 0.01 for one vol point.
    Vega {
        bump: f64,
    },
    ScenarioValue(Scenario),
    ScenarioPnl(Scenario),
}

#[derive(Debug, Clone, Copy)]
pub struct RiskRequest {
    pub option: EuropeanForward,
    pub measure: Measure,
}

#[derive(Debug, Clone, Copy)]
pub struct RiskEstimate {
    pub value: f64,
    pub standard_error: f64,
    pub observations: u64,
    /// Paths per leg, including both members of each antithetic pair.
    pub payoff_paths: u64,
    pub requested: Backend,
    pub actual: Execution,
    pub rng: Rng,
    pub fallback: Option<Fallback>,
}

#[derive(Clone, Copy)]
struct Stencil {
    legs: [EuropeanForward; 3],
    weights: [f64; 3],
    count: usize,
}

impl RiskRequest {
    fn stencil(self) -> Result<Stencil, Error> {
        self.option.validate()?;
        let mut s = Stencil {
            legs: [self.option; 3],
            weights: [1.0, 0.0, 0.0],
            count: 1,
        };

        match self.measure {
            Measure::Price => {}
            Measure::ForwardDelta { bump }
            | Measure::ForwardGamma { bump }
            | Measure::Vega { bump } => {
                if !bump.is_finite() || bump <= 0.0 {
                    return Err(Error::Invalid("bump must be finite and positive"));
                }

                let gamma = matches!(self.measure, Measure::ForwardGamma { .. });
                let base = if matches!(self.measure, Measure::Vega { .. }) {
                    self.option.volatility
                } else {
                    self.option.forward
                };

                if (base + bump).to_bits() == base.to_bits()
                    || (base - bump).to_bits() == base.to_bits()
                {
                    return Err(Error::Invalid("bump is below input resolution"));
                }

                if gamma {
                    let w = 1.0 / (bump * bump);
                    s.count = 3;
                    s.legs[1].forward += bump;
                    s.legs[2].forward -= bump;
                    s.weights = [-2.0 * w, w, w];
                } else {
                    s.count = 2;
                    if matches!(self.measure, Measure::Vega { .. }) {
                        s.legs[0].volatility += bump;
                        s.legs[1].volatility -= bump;
                    } else {
                        s.legs[0].forward += bump;
                        s.legs[1].forward -= bump;
                    }
                    s.weights = [0.5 / bump, -0.5 / bump, 0.0];
                }

                if s.weights[..s.count]
                    .iter()
                    .any(|w| !w.is_finite() || *w == 0.0)
                {
                    return Err(Error::Invalid(
                        "bump produces invalid stencil coefficients",
                    ));
                }
            }
            Measure::ScenarioValue(shock) | Measure::ScenarioPnl(shock) => {
                if !shock.forward_shift.is_finite()
                    || !shock.volatility_shift.is_finite()
                    || !shock.discount_multiplier.is_finite()
                    || shock.discount_multiplier <= 0.0
                {
                    return Err(Error::Invalid("invalid scenario"));
                }

                let mut changed = self.option;
                changed.forward += shock.forward_shift;
                changed.volatility += shock.volatility_shift;
                changed.discount *= shock.discount_multiplier;

                if matches!(self.measure, Measure::ScenarioPnl(_)) {
                    s.count = 2;
                    s.legs[1] = changed;
                    s.weights = [-1.0, 1.0, 0.0];
                } else {
                    s.legs[0] = changed;
                }
            }
        }

        for leg in &s.legs[..s.count] {
            leg.validate()?;
        }
        Ok(s)
    }

    /// Exact Black-price stencil, including finite-bump truncation effects.
    pub fn analytic_stencil(self) -> Result<f64, Error> {
        let s = self.stencil()?;
        let anchor = s.legs[0].analytic_price()?;
        let mut weights = s.weights[0];
        let mut difference = 0.0;

        for j in 1..s.count {
            weights += s.weights[j];
            difference += s.weights[j] * (s.legs[j].analytic_price()? - anchor);
        }

        let value = weights * anchor + difference;
        if value.is_finite() {
            Ok(value)
        } else {
            Err(Error::Numerical)
        }
    }
}

fn sample(o: EuropeanForward, z: f64, paired: bool) -> Result<f64, Error> {
    let v = o.volatility * o.expiry.sqrt();
    let drift = -0.5 * v * v;

    if !v.is_finite() || !drift.is_finite() {
        return Err(Error::Numerical);
    }

    let a = if v <= 0.0 {
        o.forward
    } else {
        o.forward * (drift + v * z).exp()
    };
    let b = if paired && v > 0.0 {
        o.forward * (drift - v * z).exp()
    } else {
        a
    };

    if !a.is_finite() || !b.is_finite() {
        return Err(Error::Numerical);
    }

    let payoff = |f: f64| (o.kind.sign() * (f - o.strike)).max(0.0);
    let value = o.discount
        * if paired {
            0.5 * payoff(a) + 0.5 * payoff(b)
        } else {
            payoff(a)
        };

    if value.is_finite() {
        Ok(value)
    } else {
        Err(Error::Numerical)
    }
}

impl Pricer {
    pub fn risk_batch(
        &mut self,
        requests: &[RiskRequest],
        config: McConfig,
    ) -> Result<Vec<RiskEstimate>, Error> {
        if requests.is_empty() || requests.len() > 256 {
            return Err(Error::Invalid("batch size must be 1..256"));
        }

        let n = config.observations()?;
        let stencils: Vec<_> = requests
            .iter()
            .map(|r| r.stencil())
            .collect::<Result<_, _>>()?;

        match &mut self.engine {
            Engine::Rust => {
                let mut rng = Xoshiro256StarStar::seed_from_u64(config.seed);
                let mut stats = vec![Moments::default(); stencils.len()];
                let stochastic = stencils.iter().any(|s| {
                    s.legs[..s.count]
                        .iter()
                        .any(|o| o.volatility > 0.0 && o.expiry > 0.0)
                });

                for _ in 0..n {
                    let z = if stochastic { rng.next_gaussian() } else { 0.0 };

                    for (s, m) in stencils.iter().zip(&mut stats) {
                        let anchor = sample(s.legs[0], z, config.antithetic)?;
                        let mut weights = s.weights[0];
                        let mut difference = 0.0;

                        for j in 1..s.count {
                            weights += s.weights[j];
                            difference += s.weights[j]
                                * (sample(s.legs[j], z, config.antithetic)? - anchor);
                        }

                        m.add(weights * anchor + difference);
                    }
                }

                stats
                    .into_iter()
                    .map(|m| {
                        let se = m.se();
                        if !m.mean.is_finite()
                            || !m.m2.is_finite()
                            || !se.is_finite()
                        {
                            return Err(Error::Numerical);
                        }

                        Ok(RiskEstimate {
                            value: m.mean,
                            standard_error: se,
                            observations: n,
                            payoff_paths: config.payoff_paths,
                            requested: self.requested,
                            actual: Execution::RustCpu,
                            rng: Rng::Xoshiro256,
                            fallback: if self.requested == Backend::Auto {
                                Some(Fallback::NativeFeatureDisabled)
                            } else {
                                None
                            },
                        })
                    })
                    .collect()
            }
            #[cfg(feature = "native")]
            Engine::Native(context) => {
                let input: Vec<_> = stencils
                    .iter()
                    .map(|s| {
                        let mut out = fq_cupricer_sys::Stencil {
                            size: size_of::<fq_cupricer_sys::Stencil>() as u32,
                            version: 1,
                            leg_count: s.count as u32,
                            coefficients: s.weights,
                            ..Default::default()
                        };

                        for j in 0..s.count {
                            let o = s.legs[j];
                            out.legs[j] = fq_cupricer_sys::European {
                                size: size_of::<fq_cupricer_sys::European>() as u32,
                                version: 1,
                                forward: o.forward,
                                strike: o.strike,
                                discount: o.discount,
                                volatility: o.volatility,
                                expiry: o.expiry,
                                kind: if matches!(o.kind, OptionType::Call) {
                                    0
                                } else {
                                    1
                                },
                                reserved: 0,
                            };
                        }

                        out
                    })
                    .collect();

                context
                    .evaluate(
                        &input,
                        fq_cupricer_sys::Config::new(
                            config.payoff_paths,
                            config.seed,
                            config.antithetic,
                        ),
                    )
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
                            || r.observations != n
                            || r.paths != config.payoff_paths
                            || !r.price.is_finite()
                            || !r.standard_error.is_finite()
                            || r.standard_error < 0.0
                            || r.fallback < 0
                            || (r.fallback != 0
                                && (self.requested != Backend::Auto || r.actual != 0))
                            || (expected < 2 && r.actual != expected)
                        {
                            return Err(Error::Protocol);
                        }

                        let (actual, rng) = match r.actual {
                            0 => (Execution::NativeCpu, Rng::Random123Philox),
                            1 => (Execution::Cuda, Rng::CurandPhilox),
                            _ => return Err(Error::Protocol),
                        };

                        Ok(RiskEstimate {
                            value: r.price,
                            standard_error: r.standard_error,
                            observations: n,
                            payoff_paths: config.payoff_paths,
                            requested: self.requested,
                            actual,
                            rng,
                            fallback: if r.fallback == 0 {
                                None
                            } else {
                                Some(Fallback::NativeInitialization(r.fallback))
                            },
                        })
                    })
                    .collect()
            }
        }
    }
}
