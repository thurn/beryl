//! Compiles the C stub libraries under `tests/stubs/` into shared libraries in `OUT_DIR`
//! and exports their paths to test targets via `VELLUM_STUB_*` environment variables. Neither the
//! desktop binary nor phone builds link them.

use std::path::{Path, PathBuf};

const STUBS: &[(&str, &str)] = &[
    ("ok", "VELLUM_STUB_OK"),
    ("bad_major", "VELLUM_STUB_BAD_MAJOR"),
    ("null_start", "VELLUM_STUB_NULL_START"),
    ("missing_card_store", "VELLUM_STUB_MISSING_CARD_STORE"),
    ("abort_frame", "VELLUM_STUB_ABORT_FRAME"),
    ("other_build", "VELLUM_STUB_OTHER_BUILD"),
    ("key_code", "VELLUM_STUB_KEY_CODE"),
];

fn main() {
    println!("cargo:rerun-if-changed=tests/stubs");
    println!("cargo:rerun-if-changed=../vellum_client/include/vellum_client.h");
    let target = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    embed_windows_manifest(&target);
    if target == "ios" || target == "android" {
        return;
    }
    let out_dir = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    let stubs_out = out_dir.join("stubs");
    std::fs::create_dir_all(&stubs_out).expect("create stubs output directory");
    let include = Path::new("../vellum_client/include");
    let compiler = cc::Build::new().cargo_metadata(false).get_compiler();

    for &(name, env_var) in STUBS {
        let src = Path::new("tests/stubs").join(format!("{name}.c"));
        let out_file = shared_library_name(&target, name);
        let out_path = stubs_out.join(out_file);
        compile_shared(&compiler, &target, include, &src, &stubs_out, &out_path);
        println!("cargo:rustc-env={env_var}={}", out_path.display());
    }
}

fn shared_library_name(target: &str, name: &str) -> String {
    if target == "macos" {
        format!("libstub_{name}.dylib")
    } else if target == "windows" {
        format!("stub_{name}.dll")
    } else {
        format!("libstub_{name}.so")
    }
}

fn compile_shared(
    compiler: &cc::Tool,
    target: &str,
    include: &Path,
    src: &Path,
    stubs_out: &Path,
    out_path: &Path,
) {
    let mut cmd = compiler.to_command();
    if compiler.is_like_msvc() {
        let obj = stubs_out.join(
            src.file_stem()
                .expect("stub stem")
                .to_string_lossy()
                .into_owned()
                + ".obj",
        );
        cmd.arg("/nologo")
            .arg("/LD")
            .arg("/W4")
            .arg("/WX")
            // The stubs call `fopen`, which the Windows SDK marks deprecated, and `clang-cl`
            // (the cross-build's compiler) turns that warning into an error under `/WX`.
            .arg("/D_CRT_SECURE_NO_WARNINGS")
            .arg(format!("/I{}", include.display()))
            .arg(src)
            .arg(format!("/Fo{}", obj.display()))
            .arg(format!("/Fe{}", out_path.display()));
    } else {
        cmd.arg("-shared");
        if target != "windows" {
            cmd.arg("-fPIC");
        }
        cmd.arg("-Wall")
            .arg("-Wextra")
            .arg("-Werror")
            .arg("-I")
            .arg(include)
            .arg(src)
            .arg("-o")
            .arg(out_path);
    }
    let output = cmd.output().expect("run C compiler for stub library");
    assert!(
        output.status.success(),
        "failed to compile {}:\nstdout: {}\nstderr: {}",
        src.display(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
}

/// Embeds `app.manifest` (execution level, Windows 10 support, long paths, UTF-8, Common Controls 6) in the Windows executable
/// through the linker's own manifest support, which `link.exe` and the `lld-link` of the Linux
/// cross build both have, so no resource compiler is needed.
fn embed_windows_manifest(target_os: &str) {
    println!("cargo:rerun-if-changed=app.manifest");
    let env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_os != "windows" || env != "msvc" {
        return;
    }
    let manifest = std::fs::canonicalize("app.manifest").expect("app.manifest");
    let manifest = manifest.display().to_string();
    let manifest = manifest.strip_prefix(r"\\?\").unwrap_or(&manifest);
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{manifest}");
    println!("cargo:rustc-link-arg-bins=/MANIFESTUAC:NO");
}
