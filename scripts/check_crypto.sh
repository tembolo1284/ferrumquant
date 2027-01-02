#!/usr/bin/env bash
set -euo pipefail

FQ_ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$FQ_ROOT"

cargo fmt --all -- --check
cargo clippy -p fq-crypto --all-targets --locked -- -D warnings
cargo test -p fq-crypto --locked
cargo run -p fq-crypto --example basis_carry --locked
cargo run -p fq-crypto --example crypto_options --locked
cargo run -p fq-crypto --example crypto_settlement --locked
cargo run -p fq-crypto --example crypto_expiry_pnl --locked
cargo run -p fq-crypto --example crypto_variation_margin --locked
cargo run -p fq-crypto --example crypto_collateral --locked
cargo run -p fq-crypto --example crypto_liquidity --locked
cargo run -p fq-crypto --example crypto_carry_replay --locked
cargo run -p fq-crypto --example crypto_smile --locked
cargo run -p fq-crypto --example crypto_surface --locked
cargo run -p fq-crypto --example crypto_scenarios --locked
cargo run -p fq-crypto --example crypto_financing --locked
cargo run -p fq-crypto --example crypto_funding --locked
cargo run -p fq-crypto --example crypto_option_risk --locked
cargo run -p fq-crypto --example crypto_market_fit --locked
cargo run -p fq-crypto --example crypto_quote_risk --locked
cargo run -p fq-crypto --example crypto_anchor_risk --locked
cargo run -p fq-crypto --example crypto_input_scenarios --locked
cargo run -p fq-crypto --example crypto_option_quotes --locked
cargo run -p fq-crypto --example crypto_option_chain --locked
cargo run -p fq-crypto --example crypto_smooth_smile --locked
cargo run -p fq-crypto --example crypto_smile_wings --locked
cargo run -p fq-crypto --example crypto_surface_fit --locked
cargo run -p fq-crypto --example crypto_premium_risk --locked
cargo run -p fq-crypto --example crypto_surface_scenario --locked
python3 scripts/select_inverse_sample.py --check
python3 scripts/test_inverse_panel.py
cargo run -p fq-crypto --example crypto_inverse_replay --locked
cargo run -p fq-crypto --example crypto_surface_basis --locked
cargo run -p fq-crypto --example crypto_strike_holdout --locked
cargo run -p fq-crypto --example crypto_basis_risk --locked
cargo run -p fq-crypto --example crypto_relative_value --locked
python3 -B scripts/test_option_research.py
python3 -B scripts/test_option_bounds.py
python3 -B scripts/test_calendar_bounds.py
python3 -B scripts/test_quote_robustness.py
