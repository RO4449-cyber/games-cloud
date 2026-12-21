fn main() {
    embed_oauth_client();
    tauri_build::build()
}

/// Bake the Google OAuth client from the gitignored `../.env` (or the build
/// environment) into the binary, so release builds work without a `.env` beside
/// them. Missing values are fine: the app then reports a clear error at sign-in.
fn embed_oauth_client() {
    const VARS: [&str; 2] = ["GOOGLE_OAUTH_CLIENT_ID", "GOOGLE_OAUTH_CLIENT_SECRET"];
    println!("cargo:rerun-if-changed=../.env");
    for v in VARS {
        println!("cargo:rerun-if-env-changed={v}");
    }
    let from_file = std::fs::read_to_string("../.env").unwrap_or_default();
    for v in VARS {
        let value = std::env::var(v).ok().filter(|s| !s.trim().is_empty()).or_else(|| {
            from_file.lines().find_map(|l| {
                let (k, val) = l.split_once('=')?;
                (k.trim() == v).then(|| val.trim().trim_matches('"').to_string())
            })
        });
        if let Some(val) = value.filter(|s| !s.is_empty()) {
            println!("cargo:rustc-env={v}={val}");
        }
    }
}
