#!/usr/bin/env python3
"""Register the copied Rust adapter and update both projects' documentation."""
import argparse
import re
from pathlib import Path

ROOT=Path(__file__).resolve().parents[1]


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        '--cupricer',
        type=Path,
        help='Optional cuPricer root for validation-status updates'
    )
    args=parser.parse_args()

    required=[
        'crates/fq-cupricer-sys/Cargo.toml',
        'crates/fq-cupricer-sys/build.rs',
        'crates/fq-cupricer-sys/src/lib.rs',
        'crates/fq-cupricer-sys/src/native.rs',
        'crates/fq-gpu/Cargo.toml',
        'crates/fq-gpu/src/lib.rs',
        'crates/fq-gpu/tests/batch.rs',
        'crates/fq-gpu/examples/forward_batch.rs',
        'docs/gpu.md',
    ]
    for name in required:
        if not (ROOT/name).is_file():
            raise SystemExit('Copy this file first: '+name)

    changes={}

    def edit(p,fn):
        old=p.read_text()
        new=fn(old).rstrip()+'\n'
        if new!=old:
            changes[p]=new

    def append(s,text):
        return s if text.strip() in s else s.rstrip()+'\n\n'+text.strip()+'\n'

    def manifest(s):
        for key,entries in [
            ('members',['crates/fq-cupricer-sys','crates/fq-gpu']),
            ('default-members',['crates/fq-gpu']),
        ]:
            pattern=r'(?ms)^'+key+r'\s*=\s*\[(.*?)\]'

            def replace(m):
                body=m.group(1)
                missing=[
                    entry for entry in entries
                    if '"'+entry+'"' not in body
                ]
                if not missing:
                    return m.group(0)
                body=body.rstrip()
                if body and not body.endswith(','):
                    body+=','
                return (
                    key+' = ['+body+'\n'
                    +''.join('    "'+entry+'",\n' for entry in missing)
                    +']'
                )

            s,count=re.subn(pattern,replace,s,count=1)
            if count!=1:
                raise RuntimeError('Missing Cargo workspace '+key)
        return s

    edit(ROOT/'Cargo.toml',manifest)

    def once(s,old,new):
        if new in s:
            return s
        if s.count(old)!=1:
            raise RuntimeError('Expected one occurrence: '+old)
        return s.replace(old,new,1)

    edit(
        ROOT/'crates/fq-gas/src/storage.rs',
        lambda s:once(
            once(
                s,
                '            for i in 0..=n {\n'
                '                let lo = (i as i64 - max_dn).max(0);',
                '            for (i, current) in cur.iter_mut().enumerate() {\n'
                '                let lo = (i as i64 - max_dn).max(0);'
            ),
            '                cur[i] = best;',
            '                *current = best;'
        )
    )

    old_compare='\n'.join([
        '                if j > i {',
        '                    // A later quote cannot move an earlier node in a sequential bootstrap.',
        '                    assert_abs_diff_eq!(v, 0.0, epsilon = 1e-9);',
        '                } else if j == i {',
        '                    assert!(v > 0.5 && v < 1.5, "diag[{i}] = {v}");',
        '                }',
    ])
    new_compare='\n'.join([
        '                match j.cmp(&i) {',
        '                    std::cmp::Ordering::Greater => {',
        '                        // A later quote cannot move an earlier node.',
        '                        assert_abs_diff_eq!(v, 0.0, epsilon = 1e-9);',
        '                    }',
        '                    std::cmp::Ordering::Equal => {',
        '                        assert!(v > 0.5 && v < 1.5, "diag[{i}] = {v}");',
        '                    }',
        '                    std::cmp::Ordering::Less => {}',
        '                }',
    ])
    edit(
        ROOT/'crates/fq-rates/src/curve/jacobian.rs',
        lambda s:once(s,old_compare,new_compare)
    )

    old_counts=(
        'Current\n'
        'counts: 337 Rust tests across the ten library crates and 316 Python tests\n'
        '(QuantLib-Python cross-checks included; they skip when QuantLib is absent).'
    )
    edit(ROOT/'README.md',lambda s:append(s.replace(
        old_counts,
        'The Rust and Python suites include QuantLib-Python cross-checks, which skip\n'
        'when QuantLib is absent.'
    ),'''## Optional cuPricer execution: Phase 9B

fq-gpu prices European lognormal forward batches through a Rust CPU fallback
or the optional cuPricer C ABI. Normal workspace builds require no CUDA or C++
library. Native CPU/CUDA linking is opt-in and reports the backend and RNG used.
See [GPU integration](docs/gpu.md) for setup, tests and model restrictions.
'''))

    edit(ROOT/'docs/design.md',lambda s:append(s,'''## Optional native execution

fq-gpu accepts explicit European forward/discount inputs. Existing instrument
and analytical APIs remain unchanged. The model seam does not include Hull-White
rates Bermudans or Clewlow-Strickland commodity paths. Unsafe FFI and handle
ownership are confined to fq-cupricer-sys; the application adapter retains the
workspace's unsafe-code denial. Native contexts are neither Send nor Sync.
See [GPU integration](gpu.md) for fallback, covariance and ownership rules.
'''))

    edit(ROOT/'docs/validation.md',lambda s:append(s,'''## Phase 9B cuPricer adapter

Default-feature Rust CPU checks and native CPU C ABI checks passed locally,
including analytical comparisons, reproducibility, metadata, invalid requests
and numerical overflow rejection. Native layout is checked against the C header
at build time. CUDA adapter execution remains a separate target-machine check;
the original Phase 9A C ABI GPU tests and sanitizers passed on CUDA 12.6.

See [GPU integration](gpu.md) for commands. A Rust native integration test is
ignored in ordinary runs because it explicitly requires a CUDA-enabled library
and working GPU. Run it by name with --ignored on that setup. Ordinary workspace
CI does not link cuPricer or silently count a skipped CUDA test as GPU validation.
'''))

    if args.cupricer:
        root=args.cupricer.resolve()
        if 'finite(drift)' not in (
            root/'include/qmc/detail/cup_engine.hpp'
        ).read_text():
            raise SystemExit(
                'Copy the updated cuPricer cup_engine.hpp before integrating.'
            )

        old=(
            'These host checks do not exercise the GPU kernel. Target CUDA 12.6 execution\n'
            'and all four device sanitizer tools remain pending for this new API. Earlier\n'
            'Phase 8 validation does not validate Phase 9A.'
        )
        new=(
            'The original Phase 9A implementation subsequently passed the full target CUDA\n'
            '12.6 suite and all four device sanitizer tools. Phase 9B adds a finite-transition\n'
            'guard in cup_engine.hpp; rebuild and recheck that change on the target. Rust\n'
            'CUDA adapter execution remains pending until its explicit integration test runs.'
        )

        def status(s):
            if new in s:
                return s
            if old not in s:
                raise RuntimeError(
                    'Unexpected cuPricer docs/16-c_abi.md validation text'
                )
            return s.replace(old,new,1)

        edit(root/'docs/16-c_abi.md',status)

        def next_steps(s):
            s=s.replace(
                'Target CUDA execution and sanitizer\n'
                'validation of the new API remain pending.',
                'The original C ABI target tests and all four device tools passed. Phase 9B\n'
                'adds a numerical guard that needs target rechecking; Rust CUDA validation is separate.'
            )
            s=s.replace(
                '## Phase 10: forwards, discounting and SABR',
                '## Phase 10: model and calibration integration'
            )
            return s.replace(
                'Add explicit forward/discount-factor inputs, Black-76 and Bachelier references,\n'
                'then CPU SABR smile evaluation, calibration and parameter sensitivities.',
                "Reuse ferrumquant's existing Black-76, Bachelier and SABR smile/calibration\n"
                'foundations. Extend model/convention coverage and parameter sensitivities;\n'
                'measure whether calibration or scenario batches justify GPU acceleration.'
            )

        edit(root/'docs/13-next_steps.md',next_steps)

    for p,text in changes.items():
        p.write_text(text)
        print('Updated',p)

    print('Run cargo fmt --all, then the commands in docs/gpu.md.')


if __name__=='__main__':
    main()
