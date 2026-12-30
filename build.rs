// Record only a caller-supplied, literal lowercase source SHA. No discovery,
// Git commands, file reads, clock, network or raw environment diagnostics.
fn main() {
    println!("cargo:rerun-if-env-changed=CONCLAVE_BUILD_SOURCE_SHA");
    let recorded = std::env::var_os("CONCLAVE_BUILD_SOURCE_SHA")
        .and_then(|value| value.into_string().ok())
        .filter(|value| {
            value.len() == 40
                && value
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
        .unwrap_or_default();
    // Always emit an explicit value (including empty). Never forward
    // malformed/raw input into Cargo's line-oriented instruction protocol.
    println!("cargo:rustc-env=CONCLAVE_RECORDED_BUILD_SOURCE_SHA={recorded}");
}
