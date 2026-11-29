//! libvpx's encoder API (`vpx/vpx_encoder.h`, and VP8's and VP9's controls,
//! `vpx/vp8cx.h`), bound from the headers pkg-config finds, and the library
//! they are of linked.

use std::env;
use std::path::PathBuf;

fn main() {
    // Emits the link lines too.
    let vpx = pkg_config::probe_library("vpx")
        .expect("libvpx and its headers, found by pkg-config (Debian's libvpx-dev)");
    let bindings = bindgen::Builder::default()
        .header_contents(
            "vpx.h",
            "#include <vpx/vpx_encoder.h>\n#include <vpx/vp8cx.h>\n",
        )
        .clang_args(
            vpx.include_paths
                .iter()
                .map(|path| format!("-I{}", path.display())),
        )
        .allowlist_function("vpx_.*")
        .allowlist_type("vpx_.*|vp8e_.*|vp9e_.*")
        .allowlist_var("VPX_.*")
        // An enum is its integer in a type of its own, a constant for each
        // value: a value a newer libvpx returns is then a value like any
        // other, where Rust's own enum would have none for it.
        .default_enum_style(bindgen::EnumVariation::NewType {
            is_bitfield: false,
            is_global: false,
        })
        // libvpx's comments are Doxygen's, which rustdoc reads as Markdown.
        .generate_comments(false)
        .layout_tests(false)
        .parse_callbacks(Box::new(bindgen::CargoCallbacks::new()))
        .generate()
        .expect("bindings for libvpx's encoder API");
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("cargo's OUT_DIR"));
    bindings
        .write_to_file(out.join("vpx.rs"))
        .expect("the bindings written");
}
