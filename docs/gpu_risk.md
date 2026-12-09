# Phase 9D: coupled European Greeks and scenario revaluation

`fq_gpu::risk` adds forward delta, forward gamma, decimal-volatility vega,
scenario values and scenario P&L to the existing forward execution API.
Rust CPU, native CPU and explicit CUDA use the same request conventions.

The native feature remains optional. Rebuild Phase 9D cuPricer first: this
adapter requires the new stencil header and shared-library symbols.

## Requests and units

Use `RiskRequest { option, measure }` with `Pricer::risk_batch`.
`Measure::Price` is the existing per-unit discounted European price.

ForwardDelta and ForwardGamma take absolute forward bumps, holding discount,
volatility and expiry fixed. Vega takes an absolute decimal-volatility bump,
holding forward, discount and expiry fixed. A vega value is per 1.0 volatility;
multiply value and SE by 0.01 to express a one-percentage-point sensitivity.

Central bumps must leave valid inputs on both sides. Vega at zero volatility
requires a different, one-sided estimator and is rejected here. Bumps that
round back to the input, or create invalid coefficients, are rejected.

`Scenario` contains an absolute forward shift, absolute volatility shift and
positive discount-factor multiplier. ScenarioValue prices the shocked inputs;
ScenarioPnl estimates shocked payoff minus base payoff on common random draws.

Strike, expiry, instrument dates and option kind remain fixed. A discount shock
is a direct input scenario, not a curve bump with recalculated FX carry.

`RiskEstimate.value` may be signed. Its SE belongs to the weighted observation,
including covariance between active legs. Antithetic pairs are single
observations. The path budget is per leg, not a count of independent legs.

Batch rows share shocks but return marginal errors only. Do not sum their SEs
or infer a portfolio error or a calibrated multi-asset correlation model.

## Prepared instruments

Use `InstrumentRiskRequest` and `Pricer::risk_instruments` for existing
PreparedOption snapshots. `InstrumentMeasure::Forward` wraps a Measure.

Quantity multiplies value once; its absolute value multiplies SE once.
Results retain the snapshot and denomination and report quote-unit risk:
commodity quote-value units or FX quote currency.

FrozenCarrySpotDelta is available for FX snapshots only. It maps an absolute
spot bump h to a forward bump (F/S)h and scales the forward derivative by F/S,
with curves and volatility held fixed. It is not a smile-adjusted market delta.
No spot gamma or curve DV01 is supplied in this phase.

**Discount dates remain instrument-specific:** futures discount to expiry in
this adapter; FX discounts to delivery with volatility time to expiry.
Scenarios preserve those resolved dates. Mixed valuation dates are rejected.

Risk outputs deliberately have no automatic base/premium-currency conversion.
Differentiating quote PV divided by spot requires the quotient rule when spot
is bumped. Dividing a quote delta by spot would omit that term. Phase 9C price
reporting conversions remain available through price_instruments.

## Sampling error and bump error

`RiskRequest::analytic_stencil()` evaluates the exact same weighted Black-price
stencil. Compare Monte Carlo results to this reference using the reported SE.

It includes finite-bump truncation effects and is not an exact infinitesimal
Greek. Separately shrink bumps and compare these analytical stencils with the
existing Black Greeks to inspect truncation bias. Smaller bumps can amplify
floating-point cancellation and gamma sampling variability.

The full local cuPricer CPU suite and fq-gpu's default, minimal and native CPU
configurations pass. Native-feature Clippy passes with warnings denied. CUDA
13.0/GCC 14 was a compile/link check only. New CUDA execution and sanitizer
results are pending the CUDA 12.6 target run below.

## Run the checks

First, from cuPricer:

```bash
./build.sh build
./build.sh test
./build.sh sanitize capi
```

Then from ferrumquant:

```bash
export CUPRICER_LIB_DIR=/home/paullopez/cpp-workspace/cupricer/build-cuda126
export CUPRICER_INCLUDE_DIR=/home/paullopez/cpp-workspace/cupricer/include
export LD_LIBRARY_PATH="$CUPRICER_LIB_DIR:/usr/local/cuda-12.6/lib64:/usr/lib/wsl/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"

cargo fmt --all -- --check
cargo test -p fq-gpu
cargo test -p fq-gpu --no-default-features
cargo test -p fq-gpu --features native
cargo clippy -p fq-gpu --features native --all-targets -- -D warnings
cargo test -p fq-gpu --features native cuda_coupled_risk -- --ignored
cargo test -p fq-gpu --features native cuda_instrument_risk_units_and_scaling -- --ignored
cargo run -p fq-gpu --features native --example risk_batch -- cuda
```

The explicit CUDA tests require actual CUDA execution with no fallback.
Ordinary test runs ignore them. The example also accepts rust, cpu and auto;
inspect its actual backend, RNG and fallback columns.

Shared market data can be Send + Sync. Native execution handles are per-worker
resources and remain neither Send nor Sync. See [design](design.md),
[execution](gpu.md) and [instrument mapping](gpu_instruments.md).
