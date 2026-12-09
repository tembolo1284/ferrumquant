# Phase 9B: optional cuPricer execution

fq-gpu supplies an explicit European lognormal forward execution API. It does
not replace ferrumquant's analytical pricers or route all products to CUDA.
The native feature is disabled by default, so ordinary workspace builds need
neither cuPricer nor CUDA. Rust 1.85.1 was used for local adapter validation.

## Model and units

EuropeanForward contains forward, strike, discount factor, constant lognormal
volatility, expiry in years and fq-core's OptionType. The payoff is
D * max(sign * (F_T - K), 0), with zero-drift lognormal forward dynamics.
F, K and D must be positive; volatility and expiry must be nonnegative and finite.
Discount factors above one and deterministic limits are supported.

Output price and SE are per unit quantity. Apply quantity to price and absolute
quantity to SE. For FX, use the delivery forward and quote discount factor,
with time to expiry for volatility. Dates, curves, currency and premium
conventions remain the caller's responsibility. The original price API returns no Greeks. See [coupled risk](gpu_risk.md)
for the additive Phase 9D API.

Hull-White rates Bermudans, Clewlow-Strickland commodity paths, path-dependent
contracts and SABR simulation are outside the supported model. fq-core already
has SABR smile evaluation/calibration; do not duplicate it in cuPricer. Supplying
a strike's SABR implied volatility to a European formula is a smile approximation,
not a simulation of SABR dynamics.

## Files and safety

- fq-cupricer-sys owns raw C declarations, checked layouts and native handles.
- fq-gpu exposes safe Rust requests, results, validation and a Rust CPU fallback.
- The existing instrument APIs and Python bindings are unchanged.

Unsafe code is allowed only in the isolated sys crate. The high-level crate
inherits the workspace's unsafe-code denial. Raw extern declarations are private.
Native-feature pricers are intentionally neither Send nor Sync; create one per
worker and reuse it. No pointers or Rust-owned arrays escape a synchronous call.
Drop releases a native handle without panicking. close consumes it and reports
cleanup errors; never retry destruction on an already consumed handle.

Native linking initially supports 64-bit Linux/WSL without cross-compilation.
A build-time C probe checks the supplied header's version, sizes and key offsets.
Rust compile-time checks and a runtime ABI-version check complement that probe.
Use the header and shared library from the same cuPricer build/install revision.

## Without a native dependency

```bash
cargo test -p fq-gpu
cargo clippy -p fq-gpu -p fq-cupricer-sys --all-targets -- -D warnings
cargo run -p fq-gpu --example forward_batch -- rust
cargo run -p fq-gpu --example forward_batch -- auto
```

RustCpu explicitly selects the serial Rust xoshiro256** estimator. Without the
native feature, Auto selects that same estimator and reports
NativeFeatureDisabled as the fallback reason. NativeCpu and Cuda return an error
when the feature is disabled. Existing analytical functions remain available
and are generally preferable to MC for an individual vanilla option.

The Rust fallback is serial. Settings.workers applies to native CPU execution;
it does not promise multicore execution in the Rust fallback.

## With the native library

First copy the updated cup_engine.hpp into cuPricer and rebuild it. The update
rejects overflowed lognormal transition coefficients, including finite volatility
inputs whose squared magnitude overflows. It does not change normal-case pricing.

```bash
cd /home/paullopez/cpp-workspace/cupricer
./build.sh check

cd /home/paullopez/rust-workspace/ferrumquant
export CUPRICER_LIB_DIR=/home/paullopez/cpp-workspace/cupricer/build-cuda126
export CUPRICER_INCLUDE_DIR=/home/paullopez/cpp-workspace/cupricer/include
export LD_LIBRARY_PATH="$CUPRICER_LIB_DIR:/usr/local/cuda-12.6/lib64:/usr/lib/wsl/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"

cargo test -p fq-gpu --features native
cargo clippy -p fq-gpu --features native --all-targets -- -D warnings
cargo run -p fq-gpu --features native --example forward_batch -- cpu
```

CUPRICER_LIB_DIR must contain libcupricer_c.so and its SONAME symlinks.
CUPRICER_INCLUDE_DIR points to the directory containing cupricer/cup.h.
If omitted, the include directory defaults to the library directory's parent
plus include. CC, if supplied, names one C compiler executable for the layout probe.
No native library is downloaded or built by Cargo.

A CPU-only cuPricer build also works: use its library directory and no CUDA
runtime path. A CUDA-enabled library still requires CUDA runtime libraries to
load, even when NativeCpu is requested. Auto cannot repair loader failures.
Using --all-features also opts into native linking and requires these settings.
The optional Cargo feature enables native CPU/CUDA linking; it does not determine
whether the supplied cuPricer library itself was built with CUDA.

## Explicit CUDA acceptance

On the CUDA-enabled target:

```bash
cargo test -p fq-gpu --features native cuda_reference_and_explicit_backend -- --ignored
cargo run -p fq-gpu --features native --example forward_batch -- cuda
cargo run -p fq-gpu --features native --example forward_batch -- auto
```

The CUDA-specific integration test is ignored by ordinary runs. Invoking it by
name with --ignored requires successful CUDA execution and Cuda metadata;
unavailability is an error rather than an accepted CPU substitution.
The native-feature tests exercise NativeCpu and Auto without requiring a GPU.
With a CPU-only library, Auto reports native CPU and the C ABI's not-built code.

Cuda is strict. Auto attempts CUDA at context creation and can select native
CPU if initialization fails. Later CUDA execution failures return an error and
are not silently retried on CPU. Results expose requested backend, actual
execution, RNG family and optional fallback reason.

CUDA contexts retain buffers, use synchronous default-stream calls and select
their device on the calling thread without restoring the previous device.
The C API may synchronize unrelated work on the device. Stream isolation and
remote service scheduling are not implemented in this phase.

## Statistics and reproducibility

payoff_paths counts terminal payoff evaluations, at most 2^26. Antithetic mode
requires an even count of at least four; observations counts pair means.
Unpaired mode requires at least two. Batches contain 1..256 contracts.

Rust CPU uses xoshiro256** with cached Gaussian draws. Native CPU uses Random123
Philox; native CUDA uses cuRAND Philox. Equal seeds do not mean identical paths
across these implementations. Compare them statistically against Black and each
other. Repeated runs reproduce on a fixed backend/build. Native CPU worker count
does not alter its values. Changing backend can change the random realization.

Contracts in a batch share shocks. Marginal standard errors therefore cannot be
combined as independent portfolio errors. The adapter returns marginal estimates
only. No portfolio covariance or portfolio SE is claimed.

The example prints ferrumquant's independent Black references and applies a
six-SE diagnostic allowance. This is not a proof or a finite-sample guarantee.
Non-finite paths or moments return an error; observations are not dropped.

## Validation status and next steps

Local default-feature Rust tests and native CPU integration tests passed, with
format and Clippy checks on Rust 1.85.1. Tests cover analytical prices,
repeatability, deterministic limits, discount scaling, observation counts,
invalid requests, batch limits, visible fallback and numerical overflow.
The finite-transition regression fails against the old native sampler and
passes after rebuilding with the guard.

The target Phase 9B run passed native tests, Clippy and the explicitly
requested CUDA integration test, including overflow rejection and context reuse.
The forward_batch example reported Cuda, CurandPhilox and no fallback; its two
prices differed from Black by about 0.29 and 0.56 SE. The updated cuPricer check
also passed. These results apply to the tested Phase 9B execution path.

The full default-feature workspace test suite, formatting and workspace Clippy
checks passed locally. Native CPU tests and adapter Clippy checks also passed.
The integration helper includes two existing Clippy style cleanups in the
storage loop and curve test without changing their calculations.
Cargo.lock changes when the new local crates are
registered; commit the regenerated lockfile with the source.

Phase 9C adds instrument-specific convenience adapters. Later extensions
can expose supported risk metrics. A gRPC pricing service could own contexts and accept bounded
batches from remote clients. It would use this same C ABI through the Rust
adapter, while adding service deadlines and resource controls separately.

## Phase 9C instrument inputs

The default instruments feature adds Rust-only futures-option and FX-vanilla
adapters. Native linking is still opt-in; --no-default-features retains the
minimal execution API. See [Instrument adapters](gpu_instruments.md) for units,
validation and the separate target CUDA acceptance commands.
