use fq_core::math::OptionType;
use fq_gpu::risk::{Measure, RiskRequest, Scenario};
use fq_gpu::{Backend, EuropeanForward, McConfig, Pricer, Settings};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let backend = match std::env::args().nth(1).as_deref() {
        None | Some("rust") => Backend::RustCpu,
        Some("cpu") => Backend::NativeCpu,
        Some("cuda") => Backend::Cuda,
        Some("auto") => Backend::Auto,
        _ => return Err("usage: risk_batch [rust|cpu|cuda|auto]".into()),
    };

    let o = EuropeanForward {
        forward: 100.0,
        strike: 100.0,
        discount: 0.95,
        volatility: 0.2,
        expiry: 1.0,
        kind: OptionType::Put,
    };

    let requests = [
        Measure::ForwardDelta { bump: 0.5 },
        Measure::ForwardGamma { bump: 1.0 },
        Measure::Vega { bump: 0.002 },
        Measure::ScenarioPnl(Scenario {
            forward_shift: -5.0,
            ..Default::default()
        }),
    ]
    .map(|measure| RiskRequest { option: o, measure });

    let mut pricer = Pricer::new(Settings { backend, ..Default::default() })?;
    println!("measure,value,se,black_stencil,actual,rng,fallback");

    for (request, row) in requests
        .iter()
        .zip(pricer.risk_batch(&requests, McConfig::default())?)
    {
        println!(
            "\"{:?}\",{:.10},{:.10},{:.10},{:?},{:?},{:?}",
            request.measure,
            row.value,
            row.standard_error,
            request.analytic_stencil()?,
            row.actual,
            row.rng,
            row.fallback
        );
    }

    pricer.close()?;
    Ok(())
}
