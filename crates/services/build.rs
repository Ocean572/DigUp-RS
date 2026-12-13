//! The services' own view of the vendored llama.cpp. `crates/runtime/build.rs` sets
//! `cfg(llama_unavailable)` when `Vendor/llama` isn't built, but a build-script cfg never
//! crosses a crate boundary — so this repeats the SAME check (same env var, same four
//! headers, same `<workspace root>/Vendor/llama` default) to gate the embedder's
//! consumers here: `index_service`, `search_service` and `worker` compile their
//! `LlamaEmbedder` paths out and answer the vendor-less refusal instead, so a fresh
//! clone builds without the vendor step. Keep the two checks in step.

use std::path::{Path, PathBuf};

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-env-changed=DIGUP_LLAMA_DIR");
    println!("cargo::rustc-check-cfg=cfg(llama_unavailable)");
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let vendor = match std::env::var_os("DIGUP_LLAMA_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => manifest
            .parent()
            .and_then(Path::parent)
            .map(|root| root.join("Vendor").join("llama"))
            .unwrap_or_else(|| PathBuf::from("Vendor/llama")),
    };
    let headers = ["llama.h", "mtmd.h", "mtmd-helper.h", "llama-build.h"];
    if !headers
        .iter()
        .all(|h| vendor.join("include").join(h).is_file())
    {
        println!("cargo::rustc-cfg=llama_unavailable");
    }
}
