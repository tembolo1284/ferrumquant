use fq_crypto::*;
use std::collections::BTreeMap;
#[path = "../fixtures/surface_fit.rs"]
mod demo;
#[path = "../fixtures/inverse_replay.rs"]
pub mod history;
use history::Error;

fn menu() -> Vec<SmileBasis> {
    let mut out = Vec::new();
    for core_vol in [0.25, 0.40, 0.50, 0.60] {
        for wide_vol in [0.70, 0.95, 1.30] {
            for shift in [0.025, 0.075, 0.15] {
                out.push(SmileBasis { core_vol, wide_vol, shift, floor: 0.0001 });
            }
        }
    }
    out
}

fn report(key: &str, tag: &str, f: &SurfaceFit) {
    for r in f.rows() {
        let s = &r.smile;
        let inside = s.residuals().iter().filter(|x| x.outside == 0.0).count();
        let gap = r.nodes.iter().filter_map(|n| n.calendar_gap).min_by(f64::total_cmp);
        println!(
            "row {key} {tag} {} {inside} {} {} gap={gap:?} basis={:?} weights={:?}",
            s.chain().market.carry().expiry_unix_ms(),
            s.residuals().len(),
            s.scaled_rms(),
            s.basis(),
            s.weights()
        );
    }
    match history::probe(f) {
        Ok((id, v)) => println!("probe {key} {tag} {id} {v}"),
        Err(e) => println!("probe {key} {tag} rejected {e}"),
    }
}

fn main() -> Result<(), Error> {
    let Some(path) = std::env::args().nth(1) else {
        let rows = demo::chains()?;
        let mut i = demo::inputs(&rows);
        i[0].basis.core_vol = 0.24;
        let base = fit_option_surface(&i, &demo::GRID, SurfaceWeights::PerExpiry)?;
        let s = select_surface_basis(&base, &[&[demo::basis()], &[]])?;
        if s.winner != 1 {
            return Err("synthetic selection drift".into());
        }
        println!("basis-v1 synthetic winner=1");
        return Ok(());
    };
    let mut data: BTreeMap<String, BTreeMap<u64, Vec<InverseTick>>> = BTreeMap::new();
    for line in std::fs::read_to_string(path)?.lines() {
        let (cut, t) = history::parse(line)?;
        data.entry(t.option.pair().base().code().into()).or_default().entry(cut).or_default().push(t);
    }
    let choices = menu();
    for asset in ["BTC", "ETH"] {
        let cuts = data.get(asset).ok_or("need BTC and ETH")?;
        for mode in [SurfaceWeights::PerExpiry, SurfaceWeights::Shared] {
            let mut first: Option<Vec<SmileBasis>> = None;
            for cut in [1704067205000000, 1704067210000000] {
                let rows = history::chains(cut, cuts.get(&cut).ok_or("missing cutoff")?)?;
                if rows.len() != 2 || rows.iter().any(|r| r.rows.len() != 5) {
                    return Err("need two five-strike chains".into());
                }
                let key = format!("{asset} {cut} {mode:?}");
                let base = history::fit(&rows, mode)?;
                report(&key, "fixed", &base);
                if let Some(saved) = &first {
                    let i: Vec<_> = rows.iter().zip(saved).map(|(c, &b)| SurfaceInput::new(c, b)).collect();
                    match fit_option_surface(&i, base.surface().moneyness(), mode) {
                        Ok(f) => report(&key, "reuse", &f),
                        Err(e) => println!("reuse-rejected {key} {e}"),
                    }
                }
                let s = select_surface_basis(&base, &[&choices, &choices])?;
                let rejected = s.trials.iter().filter(|t| t.scaled_sse.is_err()).count();
                let crossings = s.trials.iter().filter(|t| matches!(t.scaled_sse, Err(SurfaceFitError::Calendar { .. }))).count();
                println!("search {key} trials={} rejected={rejected} crossings={crossings} winner={}", s.trials.len(), s.winner);
                report(&key, "selected", &s.fit);
                if first.is_none() {
                    first = Some(s.trials[s.winner].bases.clone());
                }
            }
        }
    }
    Ok(())
}
