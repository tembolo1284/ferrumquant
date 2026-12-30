use fq_crypto::*;
use std::collections::BTreeMap;
#[path = "../fixtures/basis_menu.rs"]
mod choices;
#[path = "../fixtures/inverse_replay.rs"]
pub mod data;
#[path = "../fixtures/surface_fit.rs"]
mod demo;
#[path = "../fixtures/strike_holdout.rs"]
mod holdout;
use data::Error;

fn evaluate(f: &holdout::Fold, mode: SurfaceWeights) -> Result<String, Error> {
    let base = data::fit(&f.training, mode)?;
    let menu = choices::menu();
    let search = select_surface_basis(&base, &[&menu, &menu])?;
    let (o, q) = &f.target;
    let a = score_unseen_strike(&base, o, q)?;
    let b = score_unseen_strike(&search.fit, o, q)?;
    let rejected = search.trials.iter().filter(|t| t.scaled_sse.is_err()).count();
    let pair = |s: &SmileResidual| format!("{} {} {}", s.fitted, s.scaled_error, u8::from(s.outside == 0.0));
    Ok(format!(
        "{} {} {} {} {} {} {} {} {} {} {}",
        f.forward,
        o.strike(),
        a.smooth.bid,
        a.smooth.ask,
        pair(&a.linear),
        pair(&a.smooth),
        pair(&b.smooth),
        search.winner,
        search.trials.len(),
        rejected,
        b.prediction.volatility
    ))
}

fn main() -> Result<(), Error> {
    let Some(path) = std::env::args().nth(1) else {
        let mut c = demo::chains()?;
        let r = c[0].rows.remove(3);
        let q: Vec<_> = c[0].rows.iter().map(|x| (x.option.clone(), x.observation.clone())).collect();
        c[0] = calibrate_option_chain(&c[0].calibration, &q, c[0].zero_bid, c[0].max_volatility)?;
        let fit = fit_option_surface(&demo::inputs(&c), &demo::GRID, SurfaceWeights::PerExpiry)?;
        let a = score_unseen_strike(&fit, &r.option, &r.observation)?;
        if a.smooth.error.abs() > 1e-9 {
            return Err("holdout reference drift".into());
        }
        println!("holdout-v1 synthetic recovered");
        return Ok(());
    };
    let mut groups: BTreeMap<_, Vec<InverseTick>> = BTreeMap::new();
    for line in std::fs::read_to_string(path)?.lines() {
        let (cut, t) = data::parse(line)?;
        groups.entry((cut, t.option.pair().base().clone())).or_default().push(t);
    }
    if groups.len() != 4 {
        return Err("expected four snapshots".into());
    }
    for ((cut, asset), mut ticks) in groups {
        ticks.sort_by_key(|t| (t.option.expiry_unix_ms(), t.option.strike().to_bits()));
        if ticks.len() != 10 || ticks[4].option.expiry_unix_ms() == ticks[5].option.expiry_unix_ms() {
            return Err("unexpected expiry split".into());
        }
        for block in ticks.chunks_exact(5) {
            if block.windows(2).any(|w| w[0].option.expiry_unix_ms() != w[1].option.expiry_unix_ms() || w[0].option.strike() >= w[1].option.strike()) {
                return Err("need five distinct strikes per expiry".into());
            }
        }
        for (j, t) in ticks.iter().enumerate() {
            let id = t.option.instrument_id();
            if matches!(j % 5, 0 | 4) {
                println!("edge {cut} {asset} {id}");
                continue;
            }
            let fold = holdout::omit(cut, &ticks, j);
            for mode in [SurfaceWeights::PerExpiry, SurfaceWeights::Shared] {
                let key = format!("{cut} {asset} {id} {mode:?}");
                let result = match &fold {
                    Ok(f) => evaluate(f, mode),
                    Err(e) => Err(e.to_string().into()),
                };
                match result {
                    Ok(line) => println!("score {key} {line}"),
                    Err(e) => println!("reject {key} {e}"),
                }
            }
        }
    }
    Ok(())
}
