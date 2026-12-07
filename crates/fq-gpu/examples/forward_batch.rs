use fq_core::math::OptionType;
use fq_gpu::{Backend, EuropeanForward, McConfig, Pricer, Settings};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let backend = match std::env::args().nth(1).as_deref().unwrap_or("auto") {
        "rust" => Backend::RustCpu,
        "cpu" => Backend::NativeCpu,
        "cuda" => Backend::Cuda,
        "auto" => Backend::Auto,
        _ => return Err("Use rust, cpu, cuda or auto".into()),
    };

    if std::env::args().len() > 2 {
        return Err("Only one backend argument is accepted".into());
    }

    let options = [
        EuropeanForward { forward: 100.0, strike: 100.0, discount: 0.95, volatility: 0.2, expiry: 1.0, kind: OptionType::Call },
        EuropeanForward { forward: 100.0, strike: 110.0, discount: 1.02, volatility: 0.25, expiry: 0.5, kind: OptionType::Put },
    ];

    let mut pricer = Pricer::new(Settings { backend, ..Settings::default() })?;

    let rows = pricer.price_batch(&options, McConfig::default())?;

    println!("index,price,se,black,observations,requested,actual,rng,fallback");
    for (i, (o, r)) in options.iter().zip(rows).enumerate() {
        let reference = o.analytic_price()?;
        println!(
            "{i},{:.10},{:.10},{reference:.10},{},{:?},{:?},{:?},{:?}",
            r.price, r.standard_error, r.observations, r.requested, r.actual, r.rng, r.fallback
        );

        if (r.price - reference).abs() > 6.0 * r.standard_error + 1e-10 {
            return Err("Black reference outside diagnostic allowance".into());
        }
    }

    pricer.close()?;
    Ok(())
}
