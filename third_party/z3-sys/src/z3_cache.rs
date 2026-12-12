//! Where a downloaded Z3 library is kept between builds.
//!
//! Cargo's `OUT_DIR` changes when `build.rs` changes, so a copy there is
//! downloaded again. This path stays put for one Z3 version and target.
//!
//! Unix GitHub archives ship `bin/libz3.a`. The Windows archive ships
//! `bin/libz3.dll` plus an import library at `bin/libz3.lib`. Linking that
//! import library records a runtime dependency on `libz3.dll`. Windows
//! does not search the link path at process start.

use std::path::{Path, PathBuf};

pub fn cache_root_from_env(
    cache_dir: Option<&str>,
    xdg_cache_home: Option<&str>,
    home: Option<&str>,
    userprofile: Option<&str>,
    local_app_data: Option<&str>,
    out_dir: &Path,
) -> PathBuf {
    if let Some(dir) = nonempty(cache_dir) {
        return PathBuf::from(dir);
    }
    if let Some(xdg) = nonempty(xdg_cache_home) {
        return PathBuf::from(xdg).join("z3-sys");
    }
    if let Some(home) = nonempty(home).or_else(|| nonempty(userprofile)) {
        return PathBuf::from(home).join(".cache").join("z3-sys");
    }
    if let Some(local) = nonempty(local_app_data) {
        return PathBuf::from(local).join("z3-sys");
    }
    out_dir.join("z3-sys-cache")
}

pub fn cached_static_lib(
    root: &Path,
    version: &str,
    os: &str,
    arch: &str,
    target_os: &str,
) -> PathBuf {
    let mut dir = std::string::String::from("z3-");
    dir.push_str(version);
    dir.push('-');
    dir.push_str(os);
    dir.push('-');
    dir.push_str(arch);
    root.join(dir).join(static_lib_rel(target_os))
}

fn static_lib_rel(target_os: &str) -> &'static str {
    if target_os == "windows" {
        "bin/libz3.lib"
    } else {
        "bin/libz3.a"
    }
}

/// Sibling of the Windows import library. `None` when `import_lib` is not
/// a `.lib` (Unix static archives have no companion DLL).
pub fn windows_runtime_dll(import_lib: &Path) -> Option<PathBuf> {
    if import_lib.extension().and_then(|ext| ext.to_str()) != Some("lib") {
        return None;
    }
    Some(import_lib.with_file_name("libz3.dll"))
}

/// `OUT_DIR` is either `target/<profile>/build/<pkg>/<hash>/out` (current
/// Cargo) or `target/<profile>/build/<pkg>-<hash>/out` (older Cargo).
/// Binaries land in the profile directory. Most tests land in `deps`.
/// This crate's own test harness is linked into `OUT_DIR`.
pub fn windows_dll_deploy_dirs(out_dir: &Path) -> Option<[PathBuf; 3]> {
    let parent = out_dir.parent()?;
    let grand = parent.parent()?;
    let profile = if grand.file_name().and_then(|name| name.to_str()) == Some("build") {
        grand.parent()?.to_path_buf()
    } else {
        grand.parent()?.parent()?.to_path_buf()
    };
    Some([profile.clone(), profile.join("deps"), out_dir.to_path_buf()])
}

fn nonempty(value: Option<&str>) -> Option<&str> {
    value.filter(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_cache_dir_wins() {
        let root = cache_root_from_env(
            Some("/opt/z3"),
            Some("/xdg"),
            Some("/home/builder"),
            None,
            None,
            Path::new("/out"),
        );
        assert_eq!(root, Path::new("/opt/z3"));
    }

    #[test]
    fn home_cache_is_the_default() {
        let root = cache_root_from_env(
            None,
            None,
            Some("/home/builder"),
            None,
            None,
            Path::new("/out"),
        );
        assert_eq!(root, Path::new("/home/builder/.cache/z3-sys"));
    }

    #[test]
    fn empty_env_values_are_ignored() {
        let root = cache_root_from_env(
            Some(""),
            Some(""),
            Some(""),
            Some(""),
            Some("/local"),
            Path::new("/out"),
        );
        assert_eq!(root, Path::new("/local/z3-sys"));
    }

    #[test]
    fn lib_path_includes_version_and_target() {
        let lib = cached_static_lib(Path::new("/cache"), "5.1.0", "glibc", "x64", "linux");
        assert_eq!(lib, Path::new("/cache/z3-5.1.0-glibc-x64/bin/libz3.a"));
        let win = cached_static_lib(Path::new("/cache"), "5.1.0", "win", "x64", "windows");
        assert_eq!(win, Path::new("/cache/z3-5.1.0-win-x64/bin/libz3.lib"));
    }

    #[test]
    fn windows_runtime_dll_replaces_import_lib() {
        let dll = windows_runtime_dll(Path::new("/cache/z3-5.1.0-win-x64/bin/libz3.lib"));
        assert_eq!(
            dll.as_deref(),
            Some(Path::new("/cache/z3-5.1.0-win-x64/bin/libz3.dll"))
        );
        assert!(windows_runtime_dll(Path::new("/cache/bin/libz3.a")).is_none());
    }

    #[test]
    fn windows_dll_deploy_dirs_are_profile_and_deps() {
        let current =
            windows_dll_deploy_dirs(Path::new("/work/target/release/build/z3-sys/hash/out"))
                .expect("current cargo layout");
        assert_eq!(current[0], Path::new("/work/target/release"));
        assert_eq!(current[1], Path::new("/work/target/release/deps"));
        assert_eq!(
            current[2],
            Path::new("/work/target/release/build/z3-sys/hash/out")
        );
        let older =
            windows_dll_deploy_dirs(Path::new("/work/target/release/build/z3-sys-hash/out"))
                .expect("older cargo layout");
        assert_eq!(older[0], Path::new("/work/target/release"));
        assert_eq!(older[1], Path::new("/work/target/release/deps"));
        assert!(windows_dll_deploy_dirs(Path::new("/only")).is_none());
    }
}
