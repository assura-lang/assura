fn main() {
    if std::env::var("CARGO_CFG_TARGET_ENV").ok().as_deref() == Some("msvc") {
        println!("cargo:rustc-link-arg=/DELAYLOAD:libz3.dll");
        println!("cargo:rustc-link-lib=delayimp");
    }
}
