use fq_crypto::SmileBasis;

pub fn menu() -> Vec<SmileBasis> {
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
