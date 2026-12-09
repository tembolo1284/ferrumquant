# Phase 9C: instrument adapters

fq-gpu can prepare European futures options and FX vanillas from ferrumquant
instruments and market snapshots. Existing analytical instrument methods remain
unchanged. The adapters use the same constant-volatility lognormal terminal
model as Phase 9B; they do not add new asset dynamics or early exercise.

## Feature and project boundaries

The instruments feature is enabled by default and adds Rust-only dependencies
on fq-rates, fq-fx and fq-commod-core. Native linking is still opt-in:

```bash
cargo test -p fq-gpu
cargo run -p fq-gpu --example instruments_batch -- rust
```

The minimal Phase 9B execution API remains available without domain dependencies:

```bash
cargo test -p fq-gpu --no-default-features
cargo run -p fq-gpu --no-default-features --example forward_batch -- rust
```

No cuPricer source or C ABI changes are required for Phase 9C. Use the Phase 9B
library, including its finite-transition guard. Cargo does not build or download
that library. Native linking and runtime paths follow [GPU setup](gpu.md).

## Preparing a futures option

PreparedOption::futures_with_vol takes a FuturesOption, FuturesCurve,
DiscountCurve, explicit volatility, DayCount and signed position multiplier.
Volatility is an annualized decimal lognormal/Black volatility, not a normal
volatility or a quoted percentage.
It resolves the delivery-month forward, expiry discount factor and the existing
instrument's time-to-expiry convention.

**Discount dates differ by instrument:** this futures-option adapter discounts
to expiry. The FX adapter discounts to delivery and uses volatility time to
expiry. These are the existing instrument conventions, not a universal claim
about exchange premium settlement.

FuturesOption.quantity is the contract size in underlying units. The adapter's
resolved quantity is contract size times position multiplier. A short two-lot
WTI option with 1000 barrels per contract therefore has quantity -2000.
The price already includes its discount factor; position scaling applies once.
SE scales by the absolute resolved quantity.

FuturesOption identifies a contract month but no hub; selecting the correct
FuturesCurve remains the caller's responsibility.
The core FuturesCurve carries a hub and physical units but no pricing-currency
field. Commodity quote PV is in the curve's quote-value units. The adapter does
not invent a USD currency tag or perform commodity currency conversion.

This is the European Black-76 representation in fq-commod-core. An exchange
contract's American exercise, margining or other settlement rules are not added
by this adapter. Seasonal or smile-derived volatility can be supplied explicitly
when appropriate to that European approximation. Clewlow-Strickland paths,
Asians, spreads, storage and rates Bermudans are not supported here.

## Preparing an FX vanilla

PreparedOption::fx_with_vol takes an FxVanilla, matching FxMarket, explicit
volatility and signed position multiplier. It uses FxVanilla::slice:

- Forward to the option's delivery date, including the market's spot-date carry.
- Quote-currency discount factor to delivery.
- ACT/365F volatility time to expiry, not delivery.
- Base notional times the position multiplier as resolved quantity.

The result's quote amount is the full position PV in quote currency. FxAmounts
also reports the base equivalent and selected premium-currency amount, including
SEs. Conversion divides quote PV and SE by the positive market spot, matching
FxVanilla::value. This is a deterministic reporting conversion, not a stochastic
FX conversion model. Premium currency does not change the economic payoff.
No premium-adjusted delta or other Greeks are returned.

## Snapshot and validation rules

PreparedOption owns resolved values, expiry/payment dates and metadata. It does
not hold live curve references. Reprepare it after a market update; changing
another market value cannot update an existing prepared snapshot.

The adapter rejects mismatched futures/discount reference dates and mismatched
FX option/market pairs. It revalidates the public FuturesOption fields through
its constructor. Expired instruments retain the existing instrument-layer
rejection, even though the lower-level execution API supports zero expiry.

price_instruments requires 1..256 prepared options with one common valuation
date. This prevents accidental mixing of dates, but does not prove that data
with the same date came from an atomic intraday market snapshot. The caller
still owns market-data versioning and coherence.

Position multipliers may be positive, negative or zero, but must be finite.
Non-finite quantity multiplication, scaled PV or SE rejects the request/result.
No partially scaled result vector is returned on failure.

## Output and statistical scope

InstrumentEstimate retains the PreparedOption and per-unit execution Estimate.
Its quote amount applies quantity exactly once. FX results additionally carry
base, quote and premium currency metadata and converted amounts. Backend, RNG,
fallback and observation metadata remain on per_unit.

Mixed futures and FX rows may share an execution batch. They are marginal
valuations, not a correlated multi-asset simulation. Shared shocks are a
numerical coupling, not a calibrated market correlation model. Do not combine
marginal SEs as independent portfolio errors, and do not sum unlike currencies
or unspecified commodity quote units. Portfolio covariance, risk aggregation
and automatic currency conversion are not implemented.

## Native setup and acceptance

Use the existing CUDA 12.6 cuPricer build:

```bash
export CUPRICER_LIB_DIR=/home/paullopez/cpp-workspace/cupricer/build-cuda126
export CUPRICER_INCLUDE_DIR=/home/paullopez/cpp-workspace/cupricer/include
export LD_LIBRARY_PATH="$CUPRICER_LIB_DIR:/usr/local/cuda-12.6/lib64:/usr/lib/wsl/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"

cargo test -p fq-gpu --features native
cargo clippy -p fq-gpu --features native --all-targets -- -D warnings
cargo test -p fq-gpu --features native cuda_instruments_match_existing_pricers -- --ignored
cargo run -p fq-gpu --features native --example instruments_batch -- cuda
```

The explicit CUDA test must report Cuda with no fallback. It is ignored in
ordinary runs because it requires a CUDA-enabled library and working GPU.
An unavailable GPU is an error when that test is explicitly requested.

The example submits one short futures option and one long FX option, compares
position PVs with existing FuturesOption::value_with_vol and FxVanilla::value,
and prints execution metadata. The FX base/premium amounts go to stderr.
The example does not aggregate its two rows.

## Validation status

Local Rust CPU and native CPU checks cover existing analytical instrument
references, exact per-unit replay, signed/zero position scaling, expiry versus
delivery dates, negative rates, currency conversion, immutable snapshots,
invalid public fields, mixed dates and overflow rejection. Default workspace
tests, formatting and Clippy are checked separately from optional native builds.
The minimal no-default-features configuration is also tested.

Phase 9B's explicit Rust CUDA test and forward_batch example passed on the target,
including finite-transition rejection and context reuse. That acceptance does
not establish Phase 9C's instrument mappings. The new target CUDA instrument test
and example remain pending until run explicitly.

After target acceptance, practical next steps include instrument-level risk
adapters and measured batching workloads. A remote gRPC service can follow this
execution boundary when there is a concrete remote-client requirement.

## Phase 9D: European risk adapter

Forward Greeks, frozen-carry FX spot delta and scenario revaluation use coupled
payoffs with covariance-aware errors. Quote-unit risk applies quantity once.
See [coupled risk](gpu_risk.md) for units, model limits and explicit CUDA checks.
