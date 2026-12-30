use fq_crypto::*;
use std::collections::BTreeMap;
#[path = "../fixtures/basis_menu.rs"]
mod choices;
#[path = "../fixtures/inverse_replay.rs"]
pub mod data;
#[path = "../fixtures/premium_risk.rs"]
pub mod demo;
#[path = "../fixtures/strike_holdout.rs"]
mod holdout;
use data::Error;

fn fields(v: &RelativeView) -> String {
    let b = &v.base;
    let p = &b.score.smooth;
    let (d, u) = (&v.down, &v.up);
    format!(
        "{} {} {} {} {} {} {} {} {} {} {} {} {}",
        v.winner,
        d.winner,
        u.winner,
        p.fitted,
        b.score.prediction.volatility,
        p.error,
        p.scaled_error,
        b.iv_error,
        b.edge,
        d.fixed.score.smooth.fitted,
        u.fixed.score.smooth.fitted,
        d.reselected.score.smooth.fitted,
        u.reselected.score.smooth.fitted
    )
}

fn main() -> Result<(), Error> {
    let Some(path) = std::env::args().nth(1) else {
        let mut c = demo::chains()?;
        let r = c[0].rows.remove(3);
        let a = &c[0];
        let q: Vec<_> = a.rows.iter().map(|x| (x.option.clone(), x.observation.clone())).collect();
        c[0] = calibrate_option_chain(&a.calibration, &q, a.zero_bid, a.max_volatility)?;
        let rv = strike_relative_value(&demo::inputs(&c), &demo::GRID, &[&[], &[]], &r.option, &r.observation, &demo::bump("6m-105", 0.01)?)?;
        if rv.per_expiry.base.score.smooth.error.abs() > 1e-9 {
            return Err("holdout drift".into());
        }
        println!("relative-v1 synthetic recovered");
        return Ok(());
    };
    let mut groups: BTreeMap<_, Vec<InverseTick>> = BTreeMap::new();
    for line in std::fs::read_to_string(path)?.lines() {
        let (cut, t) = data::parse(line)?;
        groups.entry((cut, t.option.pair().base().clone())).or_default().push(t);
    }
    if !(1..=128).contains(&groups.len()) {
        return Err("invalid panel size".into());
    }
    let menu = choices::menu();
    for ((cut, _), mut ticks) in groups {
        ticks.sort_by_key(|t| (t.option.expiry_unix_ms(), t.option.strike().to_bits()));
        if ticks.len() != 10 || ticks[4].option.expiry_unix_ms() == ticks[5].option.expiry_unix_ms() {
            return Err("expiry split".into());
        }
        for block in ticks.chunks_exact(5) {
            if block.windows(2).any(|w| w[0].option.expiry_unix_ms() != w[1].option.expiry_unix_ms() || w[0].option.strike() >= w[1].option.strike()) {
                return Err("need five different strikes per expiry".into());
            }
        }
        for (j, t) in ticks.iter().enumerate() {
            let id = t.option.instrument_id();
            if matches!(j % 5, 0 | 4) {
                println!("edge {cut} {id}");
                continue;
            }
            let (l, r) = (&ticks[j - 1].option, &ticks[j + 1].option);
            let k = t.option.strike();
            let n = if k - l.strike() <= r.strike() - k { l } else { r };
            let f = match holdout::omit(cut, &ticks, j) {
                Ok(f) => f,
                Err(e) => {
                    println!("reject {cut} {id} {e}");
                    continue;
                }
            };
            let (o, q) = &f.target;
            let bump = PremiumBump {
                instrument_id: format!("norm-{}", n.instrument_id()),
                specification_version: 1,
                quote_per_base: Money::new(0.000025, o.pair().quote().clone())?,
            };
            let v = match strike_relative_value(&data::training(&f.training), &data::GRID, &[&menu, &menu], o, q, &bump) {
                Ok(v) => v,
                Err(e) => {
                    println!("reject {cut} {id} {e}");
                    continue;
                }
            };
            let s = &v.per_expiry.base.score;
            let IvOutcome::Solved { volatility, .. } = s.observation.mid.outcome else {
                return Err("missing IV".into());
            };
            println!(
                "rv {cut} {id} {} {} {} {} {} {} {volatility} {:?} {:?} {} {} {} {} {} {}",
                n.instrument_id(),
                bump.quote_per_base.amount(),
                f.forward,
                o.strike(),
                s.smooth.bid,
                s.smooth.ask,
                v.initial.class,
                v.stressed.class,
                v.initial.edge,
                v.stressed.edge,
                v.initial.high - v.initial.low,
                v.absolute_iv_gap,
                fields(&v.per_expiry),
                fields(&v.shared)
            );
        }
    }
    Ok(())
}
