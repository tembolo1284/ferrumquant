use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    for name in ["CUPRICER_LIB_DIR", "CUPRICER_INCLUDE_DIR", "CC"] {
        println!("cargo:rerun-if-env-changed={name}");
    }
    if env::var_os("CARGO_FEATURE_NATIVE").is_none() {
        return;
    }

    assert_eq!(env::var("HOST").ok(), env::var("TARGET").ok(), "Native cuPricer cross-compilation is not supported yet");
    assert_eq!(env::var("CARGO_CFG_TARGET_OS").as_deref(), Ok("linux"), "Native cuPricer currently targets Linux/WSL");
    assert_eq!(env::var("CARGO_CFG_TARGET_POINTER_WIDTH").as_deref(), Ok("64"), "Native cuPricer requires a 64-bit target");

    let lib = PathBuf::from(env::var_os("CUPRICER_LIB_DIR").expect("Set CUPRICER_LIB_DIR to the directory containing libcupricer_c.so"));
    let lib = lib.canonicalize().expect("CUPRICER_LIB_DIR must exist");
    assert!(lib.join("libcupricer_c.so").is_file(), "Missing libcupricer_c.so");

    let include = env::var_os("CUPRICER_INCLUDE_DIR").map(PathBuf::from).unwrap_or_else(|| lib.parent().expect("library parent").join("include"));
    let header = include.join("cupricer/cup.h");

    assert!(header.is_file(), "Set CUPRICER_INCLUDE_DIR to cuPricer's include directory");

    println!("cargo:rerun-if-changed={}", header.display());
    println!("cargo:rerun-if-changed={}", lib.join("libcupricer_c.so").display());

    let stencil_header = include.join("cupricer/cup_stencils.h");
    assert!(stencil_header.is_file(), "Rebuild cuPricer with Phase 9D first");
    println!("cargo:rerun-if-changed={}", stencil_header.display());

    let out = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    let probe = out.join("cup_layout.c");

    fs::write(
        &probe,
        r#"
#include <stddef.h>
#include "cupricer/cup_stencils.h"
_Static_assert(CUP_STENCIL_API_VERSION == 1, "stencil version");
_Static_assert(sizeof(cup_stencil_v1) == 208, "stencil layout");
_Static_assert(offsetof(cup_stencil_v1, legs) == 16, "legs offset");
_Static_assert(offsetof(cup_stencil_v1, coefficients) == 184, "weights offset");
_Static_assert(CUP_ABI_VERSION == 1, "ABI version");
_Static_assert(sizeof(cup_context_config_v1) == 24, "context layout");
_Static_assert(sizeof(cup_mc_config_v1) == 32, "MC layout");
_Static_assert(sizeof(cup_european_v1) == 56, "option layout");
_Static_assert(sizeof(cup_result_v1) == 56, "result layout");
_Static_assert(sizeof(cup_error) == 260, "error layout");
_Static_assert(offsetof(cup_european_v1, forward) == 8, "forward offset");
_Static_assert(offsetof(cup_european_v1, option_type) == 48, "type offset");
_Static_assert(offsetof(cup_mc_config_v1, payoff_paths) == 8, "paths offset");
_Static_assert(offsetof(cup_result_v1, observations) == 24, "observations offset");
_Static_assert(offsetof(cup_result_v1, fallback_status) == 48, "fallback offset");
"#,
    )
    .expect("write C layout probe");

    let status = Command::new(env::var_os("CC").unwrap_or_else(|| "cc".into()))
        .arg("-std=c11")
        .arg("-Werror")
        .arg("-I")
        .arg(&include)
        .arg("-c")
        .arg(&probe)
        .arg("-o")
        .arg(out.join("cup_layout.o"))
        .status()
        .expect("Run a C compiler (CC must name one executable)");

    assert!(status.success(), "cuPricer C header layout check failed");

    println!("cargo:rustc-link-search=native={}", lib.display());
    println!("cargo:rustc-link-lib=dylib=cupricer_c");
}
