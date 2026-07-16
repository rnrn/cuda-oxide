/*
 * SPDX-License-Identifier: Apache-2.0
 */

fn main() {
    // The rustc-dev component's librustc_llvm rmeta records `ffi` (libffi) as
    // a native-lib dependency, but the windows-msvc dist ships no ffi.lib and
    // every libffi symbol already lives inside rustc_driver's DLL. Point the
    // linker at a checked-in empty ffi.lib so the final dylib link succeeds.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        let shim = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(".win-shim");
        println!("cargo:rustc-link-search=native={}", shim.display());
    }
}
