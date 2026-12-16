fn main() {
    // Ensure Cargo re-runs tauri-codegen whenever frontend `dist/` artifacts change,
    // avoiding stale asset hashes or mismatched `index-*.js` references in `clonebox-sfx-stub`.
    println!("cargo:rerun-if-changed=../dist");
    println!("cargo:rerun-if-changed=../dist/index.html");
    println!("cargo:rerun-if-changed=../dist/assets");

    if let Ok(out_dir) = std::env::var("OUT_DIR") {
        let codegen_dir = std::path::Path::new(&out_dir).join("tauri-codegen-assets");
        if let Ok(entries) = std::fs::read_dir(&codegen_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if let Ok(meta) = entry.metadata() {
                    if meta.is_file() && meta.len() == 0 {
                        let _ = std::fs::remove_file(&path);
                    }
                }
            }
        }
    }

    tauri_build::build()
}
