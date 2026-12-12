fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::var("CARGO_CFG_TARGET_ENV").ok().as_deref() == Some("msvc") {
        println!("cargo:rustc-link-arg=/DELAYLOAD:libz3.dll");
        println!("cargo:rustc-link-lib=delayimp");
    }
    // SAFETY: build scripts are single-threaded; no other thread reads PROTOC.
    unsafe {
        std::env::set_var(
            "PROTOC",
            protoc_bin_vendored::protoc_bin_path().expect("protoc-bin-vendored provides protoc"),
        );
    }
    tonic_prost_build::compile_protos("proto/assura.proto")?;
    Ok(())
}
