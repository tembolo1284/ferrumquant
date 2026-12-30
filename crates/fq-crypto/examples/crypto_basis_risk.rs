use fq_crypto::*;
use std::collections::BTreeMap;
#[path = "../fixtures/basis_menu.rs"]
mod choices;
#[path = "../fixtures/inverse_replay.rs"]
pub mod data;
#[path = "../fixtures/surface_scenario.rs"]
pub mod demo;
use data::Error;

fn main() -> Result<(), Error> {
    let Some(path) = std::env::args().nth(1) else {
        let c = demo::chains()?;
        let f = fit_option_surface(&demo::inputs(&c), &demo::GRID, SurfaceWeights::Shared)?;
        let r = BasisRisk::new(&f, &[&[], &[]])?.compare(&demo::book(&c)?, &demo::moves(&c)?)?;
        if r.fixed.shocked != r.reselected.book || r.frozen.book == r.fixed.shocked {
            return Err("joint shock mismatch".into());
        }
        println!("basis-risk-v1 synthetic matched");
        return Ok(());
    };
    let mut groups: BTreeMap<_, Vec<InverseTick>> = BTreeMap::new();
    for line in std::fs::read_to_string(path)?.lines() {
        let (cut, t) = data::parse(line)?;
        groups.entry((cut, t.option.pair().base().code().to_owned())).or_default().push(t);
    }
    let m = choices::menu();
    let menus: [&[SmileBasis]; 2] = [&m, &m];
    for ((cut, asset), ticks) in groups {
        let rows = data::chains(cut, &ticks)?;
        if rows.len() != 2 || rows.iter().any(|r| r.rows.len() != 5) {
            return Err("need two five-strike chains".into());
        }
        let mut p = Vec::new();
        let mut targets = Vec::new();
        for (row, n) in rows.iter().zip([-1.0, 1.0]) {
            let dist = |x: &ChainRow| (x.option.strike() - 1.0).abs();
            let o = &row.rows.iter().min_by(|a, b| dist(a).total_cmp(&dist(b))).ok_or("empty chain")?.option;
            let t = o.expiry_unix_ms();
            let call = EuropeanOption::new(format!("atm-{t}"), 1, o.pair().clone(), OptionType::Call, 1.0, t, 1.0)?.with_settlement(OptionSettlement::Base);
            p.push(SurfacePosition::new(call, n)?);
            targets.push(o);
        }
        for mode in [SurfaceWeights::PerExpiry, SurfaceWeights::Shared] {
            let f = data::fit(&rows, mode)?;
            let risk = BasisRisk::new(&f, &menus)?;
            if risk.base().trials.len() != 1369 {
                return Err("menu drift".into());
            }
            for o in &targets {
                for h in [1e-4, 5e-5, 2.5e-5] {
                    let id = o.instrument_id();
                    let key = format!("{cut} {asset} {mode:?} {id} {h}");
                    let bump = PremiumBump {
                        instrument_id: id.into(),
                        specification_version: o.specification_version(),
                        quote_per_base: Money::new(h, o.pair().quote().clone())?,
                    };
                    match risk.premium(&p, &bump) {
                        Err(e) => println!("reject {key} {e}"),
                        Ok(b) => {
                            for d in [&b.down, &b.up] {
                                if d.search.trials.len() != 1369
                                    || d.frozen.book != d.fixed.base
                                    || (d.switched_expiries.is_empty() && d.fixed.shocked != d.reselected.book)
                                {
                                    return Err("unmatched reprice".into());
                                }
                            }
                            let fmt = |x: QuoteDifferences| format!("{} {} {} {}", x.left, x.right, x.slope, x.curvature);
                            println!(
                                "risk {key} {} {} {} {} {} {}",
                                risk.base().winner,
                                b.down.search.winner,
                                b.up.search.winner,
                                b.frozen.slope,
                                fmt(b.fixed),
                                fmt(b.reselected)
                            );
                        }
                    }
                }
            }
        }
    }
    Ok(())
}
