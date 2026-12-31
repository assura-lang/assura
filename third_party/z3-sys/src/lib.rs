//! # Z3
//!
//! Z3 is a theorem prover [from Microsoft Research](https://github.com/Z3Prover/z3/).
//!
//! This crate provides low-level bindings that provide no real
//! affordances for usage from Rust and that mirror the C API.
//!
//! For bindings that are easier to use from Rust, see the higher level
//! bindings in the [Z3](https://crates.io/crates/z3/) crate.
//!
//! # Build configuration
//!
//! This crate needs to locate a Z3 library at build time. The method is
//! controlled by Cargo features and environment variables.
//!
//! ## Features
//!
//! | Feature | Behaviour |
//! |---------|-----------|
//! | *(default)* | Link against a system-installed Z3 (`brew install z3`, etc.) |
//! | `vendored` | Build Z3 from source using `cmake` and statically link it |
//! | `bundled` | **Deprecated.** Alias for `vendored`; will be removed in a future release |
//! | `gh-release` | Prebuilt Z3 from GitHub Releases. Unix links `libz3.a`. Windows links the import library and loads `libz3.dll` from that cache, or from beside the executable |
//! | `vcpkg` | Use a Z3 installed via vcpkg |
//! | `bindgen` | Regenerate `functions.rs` from local Z3 headers at build time |
//!
//! ## Environment variables
//!
//! ### `vendored` feature
//!
//! The `vendored` feature builds Z3 from source using `cmake` and statically
//! links it. The Z3 source tree is shipped inside the [`z3-src`] crate and
//! compiled locally — no network access is required at build time.
//!
//! By default the Z3 version built is whatever version `z3-src` bundles. To use
//! a specific version without managing source yourself, `gh-release` with
//! `Z3_SYS_Z3_VERSION` is a simpler alternative.
//!
//! **Using your own Z3 checkout:** Set `Z3_SRC_SOURCE_DIR` to the **absolute
//! path** of a Z3 source tree:
//!
//! ```text
//! Z3_SRC_SOURCE_DIR=/absolute/path/to/z3 cargo build
//! ```
//!
//! To use a **project-relative** path, add the following to your project's
//! `.cargo/config.toml`. The `relative = true` key tells Cargo to resolve
//! the path relative to the config file's location:
//!
//! ```toml
//! [env]
//! Z3_SRC_SOURCE_DIR = { value = "path/to/z3", relative = true }
//! ```
//!
//! > **Note:** A `z3` directory in your own project or workspace is **not**
//! > picked up automatically — you must set `Z3_SRC_SOURCE_DIR` explicitly,
//! > even if you have a Z3 git submodule in your repo.
//!
//! [`z3-src`]: https://crates.io/crates/z3-src
//!
//! ### Other variables
//!
//! | Variable | Feature | Description |
//! |----------|---------|-------------|
//! | `Z3_SYS_Z3_HEADER` | `bindgen` | Path to `z3.h`; defaults to `z3-src/z3/src/api/z3.h` |
//! | `Z3_SYS_UPDATE_GENERATED` | `bindgen` | Set to `1` to also write `src/generated/functions.rs` and `src/generated/enums.rs` |
//! | `Z3_LIBRARY_PATH_OVERRIDE` | default | Add an extra library search path for the linker |
//! | `Z3_SYS_Z3_VERSION` | `gh-release` | Z3 version to download (e.g. `4.13.0`) |
//! | `READ_ONLY_GITHUB_TOKEN` | `gh-release` | GitHub PAT to avoid API rate limits in CI |
//! | `CXXSTDLIB` | any | Override which C++ standard library to link (e.g. `c++`, `stdc++`) |
//!
//! # Example
//!
//! ```
//! use z3_sys::*;
//!
//! unsafe {
//!     let cfg = Z3_mk_config().unwrap();
//!     let ctx = Z3_mk_context(cfg).unwrap();
//!
//!     let a = Z3_mk_not(ctx, Z3_mk_eq(ctx, Z3_mk_false(ctx).unwrap(), Z3_mk_true(ctx).unwrap()).unwrap()).unwrap();
//!     let b = Z3_mk_not(ctx, Z3_mk_iff(ctx, Z3_mk_false(ctx).unwrap(), Z3_mk_true(ctx).unwrap()).unwrap()).unwrap();
//!     assert_eq!(Z3_mk_true(ctx), Z3_simplify(ctx, a));
//!     assert_eq!(Z3_mk_true(ctx), Z3_simplify(ctx, b));
//!
//!     Z3_del_config(cfg);
//!     Z3_del_context(ctx);
//! }
//! ```

#![allow(non_camel_case_types)]
#![allow(clippy::unreadable_literal)]
// Generated C API docs don't conform to Rust doc formatting conventions.
#![allow(clippy::doc_markdown)]
#![allow(clippy::doc_lazy_continuation)]
#![no_std]

mod types;

#[cfg(test)]
extern crate std;

#[cfg(test)]
mod github_status;

#[cfg(test)]
mod z3_cache;


pub use types::*;

#[cfg(not(feature = "bindgen"))]
include!("generated/functions.rs");

#[cfg(not(feature = "bindgen"))]
include!("generated/enums.rs");

#[cfg(feature = "bindgen")]
include!(concat!(env!("OUT_DIR"), "/functions.rs"));

#[cfg(feature = "bindgen")]
include!(concat!(env!("OUT_DIR"), "/enums.rs"));

include!("functions_patched.rs");

#[cfg(not(target_env = "msvc"))]
#[link(name = "z3")]
unsafe extern "C" {}

#[cfg(target_env = "msvc")]
#[link(name = "libz3")]
unsafe extern "C" {}

// The Windows GitHub archive has no static library. Process start used to
// die with STATUS_DLL_NOT_FOUND before main. Delay-load plus this CRT
// initializer maps libz3.dll from the cache (cargo install) or from the
// directory that contains the executable (a copied build tree).
#[cfg(z3_windows_dll)]
include!(concat!(env!("OUT_DIR"), "/z3_dll_wide.rs"));

#[cfg(z3_windows_dll)]
unsafe extern "system" {
    fn LoadLibraryW(name: *const u16) -> *mut core::ffi::c_void;
    fn GetModuleFileNameW(module: *mut core::ffi::c_void, filename: *mut u16, size: u32) -> u32;
}

#[cfg(z3_windows_dll)]
const LIBZ3_DLL_NAME: [u16; 9] = [
    b'l' as u16,
    b'i' as u16,
    b'b' as u16,
    b'z' as u16,
    b'3' as u16,
    b'.' as u16,
    b'd' as u16,
    b'l' as u16,
    b'l' as u16,
];

#[cfg(z3_windows_dll)]
unsafe extern "C" fn preload_z3_dll_ctor() {
    unsafe {
        if !LoadLibraryW(Z3_DLL_WIDE.as_ptr()).is_null() {
            return;
        }
        let mut buf = [0u16; 32768];
        let wrote = GetModuleFileNameW(core::ptr::null_mut(), buf.as_mut_ptr(), buf.len() as u32);
        if wrote == 0 || wrote as usize >= buf.len() {
            return;
        }
        let mut end = wrote as usize;
        while end > 0 {
            let unit = buf[end - 1];
            if unit == b'\\' as u16 || unit == b'/' as u16 {
                break;
            }
            end -= 1;
        }
        let name_len = LIBZ3_DLL_NAME.len();
        if end + name_len >= buf.len() {
            return;
        }
        buf[end..end + name_len].copy_from_slice(&LIBZ3_DLL_NAME);
        buf[end + name_len] = 0;
        LoadLibraryW(buf.as_ptr());
    }
}

#[cfg(z3_windows_dll)]
#[used]
#[unsafe(no_mangle)]
#[unsafe(link_section = ".CRT$XCU")]
static PRELOAD_Z3_DLL: unsafe extern "C" fn() = preload_z3_dll_ctor;

// Keep the libz3.dll import alive so /DELAYLOAD is not ignored when a
// particular test binary never calls into Z3.
#[cfg(z3_windows_dll)]
#[used]
static FORCE_LIBZ3_IMPORT: unsafe extern "C" fn(
    *mut core::ffi::c_uint,
    *mut core::ffi::c_uint,
    *mut core::ffi::c_uint,
    *mut core::ffi::c_uint,
) = Z3_get_version;

#[cfg(z3_windows_dll)]
#[used]
#[unsafe(link_section = ".drectve")]
static PRELOAD_Z3_DIRECTIVE: [u8; b" /INCLUDE:PRELOAD_Z3_DLL\0".len()] =
    *b" /INCLUDE:PRELOAD_Z3_DLL\0";
