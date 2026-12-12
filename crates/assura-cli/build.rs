fn main() {
    // z3-sys's rustc-link-arg does not propagate to this binary. Without
    // /DELAYLOAD the Windows loader resolves libz3.dll before main, so
    // `cargo install` dies when the DLL is only in the Z3 cache.
    if std::env::var("CARGO_CFG_TARGET_ENV").ok().as_deref() == Some("msvc") {
        println!("cargo:rustc-link-arg=/DELAYLOAD:libz3.dll");
        println!("cargo:rustc-link-lib=delayimp");
    }
}
