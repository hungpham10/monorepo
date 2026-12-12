//! Generate `pkgs/frontend/src/sites/render/ui-schema.json` from the Rust
//! `ui` types. Run:
//! `cargo run -p bundle --features schema --example ui_schema [-- <out>]`
//! Default output: `<repo>/pkgs/frontend/src/sites/render/ui-schema.json`.

use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let schema = schemars::schema_for!(bundle::ui::UiDoc);
    let text = serde_json::to_string_pretty(&schema)?;

    let out = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../../../frontend/src/sites/render/ui-schema.json")
        });
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&out, format!("{text}\n"))?;
    println!("wrote {}", out.display());
    Ok(())
}
