use std::fs;
use std::path::Path;
use std::process::ExitCode;

/// Deterministic `/fixture/probe` executable run inside the restricted `aftermath-fixture:local` container.
/// Reads only approved snapshot files under the container working directory (`.`).
fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let mode = args.get(1).map(String::as_str).unwrap_or("itinerary");

    match mode {
        "itinerary" => probe_itinerary(),
        "token-handshake" => probe_token_handshake(),
        "unrelated-compile" => probe_unrelated_compile(),
        "timeout" => {
            std::thread::sleep(std::time::Duration::from_secs(30));
            ExitCode::from(124)
        }
        other => {
            eprintln!("UNKNOWN_PROBE {other}");
            ExitCode::from(2)
        }
    }
}

fn read_or_empty(rel: &str) -> String {
    fs::read_to_string(Path::new(rel)).unwrap_or_default()
}

fn probe_itinerary() -> ExitCode {
    let cache = read_or_empty("src/cache.rs");
    if cache.contains("itin_v2") && cache.contains("dest") && !cache.contains("_dest") {
        println!("PASS itinerary: destination-scoped cache key active");
        ExitCode::SUCCESS
    } else {
        println!("FAIL CACHE_MISS: src/cache.rs missing destination segment or itin_v2 prefix");
        ExitCode::from(1)
    }
}

fn probe_token_handshake() -> ExitCode {
    let tok = read_or_empty("src/token.rs");
    let val = read_or_empty("src/validator.rs");
    if tok.contains("\"v2\"") && val.contains("\"v2\"") {
        println!("PASS token-handshake: issuer and validator agree on v2");
        ExitCode::SUCCESS
    } else {
        println!("FAIL TOKEN_MISMATCH: schema mismatch between src/token.rs and src/validator.rs");
        ExitCode::from(1)
    }
}

fn probe_unrelated_compile() -> ExitCode {
    let cache = read_or_empty("src/cache.rs");
    let types = read_or_empty("src/types.rs");
    let cache_new = cache.contains("good");
    let types_new = types.contains("u64");
    match (cache_new, types_new) {
        (true, true) => {
            println!("PASS itinerary: cache and RouteId(u64) match");
            ExitCode::SUCCESS
        }
        (false, false) => {
            println!("FAIL CACHE_MISS: original failure signature");
            ExitCode::from(1)
        }
        _ => {
            println!("FAIL COMPILE_ERROR: mismatched RouteId type in partial subset");
            ExitCode::from(101)
        }
    }
}
