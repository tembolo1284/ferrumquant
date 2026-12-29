use fq_crypto::*;
#[path = "../fixtures/inverse_replay.rs"]
mod data;
use data::*;
use std::collections::BTreeMap;

fn main() -> Result<(), Error> {
    let path = std::env::args().nth(1);
    let input = match &path {
        Some(p) => std::fs::read_to_string(p)?,
        None => SAMPLE.into(),
    };
    let mut groups = BTreeMap::new();
    let mut worst = 0.0_f64;
    let mut compared = 0;
    let mut rejected = 0;
    for line in input.lines() {
        let (cut, t) = parse(line)?;
        let id = t.option.instrument_id();
        let g = groups.entry((cut, t.option.pair().base().clone())).or_insert_with(Vec::new);
        match check_inverse_iv(&t, cut, AGE) {
            Ok(a) => {
                for v in a.gap_bp {
                    worst = worst.max(v.abs());
                }
                println!("{cut} {id} iv={:?} gaps_bp={:?} mark_outside={}", a.recovered, a.gap_bp, a.mark_outside);
                compared += 3;
            }
            Err(e) => {
                println!("{cut} {id} rejected {e}");
                rejected += 1;
            }
        }
        g.push(t);
    }
    println!("inverse-v1 points={compared} rejected={rejected} max_abs_bp={worst:.4}");
    if path.is_none() {
        if compared != 9 || rejected != 0 || worst > 2.0 {
            return Err("reference drift".into());
        }
        return Ok(());
    }
    if groups.is_empty() {
        return Err("empty replay".into());
    }
    for ((cut, asset), g) in groups {
        println!("snapshot {cut} {asset} count={}", g.len());
        let rows = match chains(cut, &g) {
            Ok(c) => c,
            Err(e) => {
                println!("chain rejected {e}");
                continue;
            }
        };
        for c in &rows {
            println!("expiry {} issues bid={:?} mid={:?} ask={:?}", c.market.carry().expiry_unix_ms(), c.bid.issues, c.mid.issues, c.ask.issues);
        }
        for mode in [SurfaceWeights::PerExpiry, SurfaceWeights::Shared] {
            let f = match fit(&rows, mode) {
                Ok(f) => f,
                Err(e) => {
                    println!("{mode:?} rejected {e}");
                    continue;
                }
            };
            for r in f.rows() {
                let s = &r.smile;
                let hits = s.residuals().iter().filter(|x| x.outside == 0.0).count();
                let gap = r.nodes.iter().filter_map(|n| n.calendar_gap).min_by(f64::total_cmp);
                println!(
                    "{mode:?} expiry={} scaled_rms={} inside={hits}/{} min_calendar_gap={gap:?}",
                    s.chain().market.carry().expiry_unix_ms(),
                    s.scaled_rms(),
                    s.residuals().len()
                );
            }
            match probe(&f) {
                Ok((id, x)) => println!("{mode:?} near_atm_slope {id} {x}"),
                Err(e) => println!("{mode:?} risk rejected {e}"),
            }
        }
    }
    Ok(())
}
