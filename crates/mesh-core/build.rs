use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        // ort-sys links CoreML Objective-C++ objects using @available checks, which reference
        // `___isPlatformVersionAtLeast` from clang's compiler-rt (`libclang_rt.osx.a`).
        // Rust passes `-nodefaultlibs` to `cc`, so we must link `clang_rt.osx` explicitly.
        if let Some(darwin_dir) = find_clang_darwin_lib_dir() {
            println!("cargo:rustc-link-search=native={}", darwin_dir.display());
            println!("cargo:rustc-link-lib=static=clang_rt.osx");
        }
    }
}

fn find_clang_darwin_lib_dir() -> Option<PathBuf> {
    let candidates: &[(&str, &[&str])] = &[
        ("clang", &["--print-resource-dir"]),
        ("xcrun", &["clang", "--print-resource-dir"]),
    ];

    for (bin, args) in candidates {
        if let Ok(output) = Command::new(bin).args(*args).output() {
            if output.status.success() {
                let raw = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if !raw.is_empty() {
                    let darwin_dir = PathBuf::from(raw).join("lib").join("darwin");
                    if darwin_dir.join("libclang_rt.osx.a").is_file() {
                        return Some(darwin_dir);
                    }
                }
            }
        }
    }
    None
}
