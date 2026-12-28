use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=static");
    println!("cargo:rerun-if-changed=static/index.html");
    println!("cargo:rerun-if-changed=static/assets");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        if let Some(lib_path) = find_clang_rt_osx() {
            println!("cargo:rustc-link-arg={}", lib_path.display());
        }
    }

    #[cfg(all(windows, feature = "standalone-winres"))]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_windows_resources();
    }
}

#[cfg(all(windows, feature = "standalone-winres"))]
fn embed_windows_resources() {
    let mut res = tauri_winres::WindowsResource::new();

    if let Ok(manifest_dir) = std::env::var("CARGO_MANIFEST_DIR") {
        let icon_path = PathBuf::from(&manifest_dir)
            .join("..")
            .join("..")
            .join("apps")
            .join("tauri")
            .join("src-tauri")
            .join("icons")
            .join("icon.ico");
        if icon_path.is_file() {
            println!("cargo:rerun-if-changed={}", icon_path.display());
            if let Some(icon_str) = icon_path.to_str() {
                res.set_icon(icon_str);
            }
        }
    }

    res.set("ProductName", "LanMesh");
    res.set(
        "FileDescription",
        "LanMesh Local Network Collaboration Daemon",
    );
    res.set("CompanyName", "LanMesh Team");
    res.set("OriginalFilename", "lan-mesh-daemon.exe");
    res.set("InternalName", "lan-mesh-daemon");
    res.set(
        "LegalCopyright",
        "Copyright (c) LanMesh Contributors (GPL-3.0-only)",
    );

    res.set_manifest(
        r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false" />
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}" />
    </application>
  </compatibility>
</assembly>"#,
    );

    res.compile()
        .expect("Failed to embed Windows resources for lan-mesh-daemon");
}

fn find_clang_rt_osx() -> Option<PathBuf> {
    let candidates: &[(&str, &[&str])] = &[
        ("clang", &["--print-resource-dir"]),
        ("xcrun", &["clang", "--print-resource-dir"]),
    ];

    for (bin, args) in candidates {
        if let Ok(output) = Command::new(bin).args(*args).output() {
            if output.status.success() {
                let raw = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if !raw.is_empty() {
                    let lib_path = PathBuf::from(raw)
                        .join("lib")
                        .join("darwin")
                        .join("libclang_rt.osx.a");
                    if lib_path.is_file() {
                        return Some(lib_path);
                    }
                }
            }
        }
    }
    None
}
