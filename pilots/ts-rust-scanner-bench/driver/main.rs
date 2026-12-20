#![forbid(unsafe_code)]

mod char_codes;
mod comment_ranges;
mod regexp;
mod scanner_ls;
mod scanner_p1;
mod scanner_p2;
mod scanner_util;
mod token_kinds;
mod unicode_properties;

use std::env;
use std::fs;
use std::time::Instant;

use token_kinds::LanguageVariant;

fn read_peak_rss_kib() -> u64 {
    let Ok(body) = fs::read_to_string("/proc/self/status") else {
        return 0;
    };
    for line in body.lines() {
        if line.starts_with("VmHWM:") {
            let mut parts = line.split_whitespace();
            let _ = parts.next();
            if let Some(num_str) = parts.next() {
                return num_str.parse::<u64>().unwrap_or(0);
            }
        }
    }
    0
}

fn parse_variant(arg: &str) -> LanguageVariant {
    if arg == "jsx" {
        LanguageVariant::Jsx
    } else {
        LanguageVariant::Standard
    }
}

fn mix_u64(state: u64, val: u64) -> u64 {
    state.wrapping_mul(1099511628211).wrapping_add(val)
}

fn hash_full_stream(res: &token_kinds::ScanResult) -> u64 {
    let mut h: u64 = 14695981039346656037;
    h = mix_u64(h, u64::try_from(res.tokens.len()).unwrap_or(0));
    for tok in &res.tokens {
        h = mix_u64(h, 1);
        h = mix_u64(h, u64::from(tok.kind.code()));
        h = mix_u64(h, u64::try_from(tok.start).unwrap_or(0));
        h = mix_u64(h, u64::try_from(tok.stop).unwrap_or(0));
        h = mix_u64(h, u64::from(tok.has_error));
        h = mix_u64(h, u64::from(tok.unterminated));
    }
    h = mix_u64(h, u64::try_from(res.comments.len()).unwrap_or(0));
    for cmt in &res.comments {
        h = mix_u64(h, 2);
        h = mix_u64(h, u64::from(cmt.kind.code()));
        h = mix_u64(h, u64::from(cmt.attachment.code()));
        h = mix_u64(h, u64::try_from(cmt.start).unwrap_or(0));
        h = mix_u64(h, u64::try_from(cmt.stop).unwrap_or(0));
        h = mix_u64(h, u64::from(cmt.unterminated));
    }
    h = mix_u64(h, u64::try_from(res.faults.len()).unwrap_or(0));
    for flt in &res.faults {
        h = mix_u64(h, 3);
        h = mix_u64(h, u64::from(flt.kind.code()));
        h = mix_u64(h, u64::try_from(flt.start).unwrap_or(0));
        h = mix_u64(h, u64::try_from(flt.stop).unwrap_or(0));
    }
    h
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.len() < 3 {
        eprintln!("usage: driver --check <file> <std|jsx> | --bench <file> <std|jsx> <warmup> <iters>");
        std::process::exit(2);
    }

    let mode = args[0].as_str();
    let input_path = args[1].as_str();
    let variant = parse_variant(args[2].as_str());

    let content = match fs::read_to_string(input_path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: failed to read input: {e}");
            std::process::exit(1);
        }
    };

    if mode == "--check" {
        let res = scanner_ls::scan_source(&content, variant);
        let full_hash = hash_full_stream(&res);
        println!(
            "tokens={} comments={} faults={} checksum={:016x} full_stream_hash={:016x} rec_tokens={} rec_comments={} rec_faults={}",
            res.token_count,
            res.comment_count,
            res.fault_count,
            full_hash,
            full_hash,
            res.tokens.len(),
            res.comments.len(),
            res.faults.len(),
        );
        return;
    }

    if mode == "--bench" && args.len() >= 5 {
        let warmup: usize = args[3].parse().unwrap_or(0);
        let iters: usize = args[4].parse().unwrap_or(1);
        let chars: Vec<char> = content.chars().collect();
        let mut sink: u64 = 0;

        for _ in 0..warmup {
            let v = parse_variant(args[2].as_str());
            let res = scanner_ls::scan_source_fast(&chars, v);
            sink = sink.wrapping_add(res.checksum);
        }

        for it in 0..iters {
            let v = parse_variant(args[2].as_str());
            let t0 = Instant::now();
            let res = scanner_ls::scan_source_fast(&chars, v);
            let elapsed_ns = u64::try_from(t0.elapsed().as_nanos()).unwrap_or(0);
            sink = sink.wrapping_add(res.checksum);
            println!(
                "iter={} ns={} tokens={} comments={} faults={} checksum={:016x}",
                it,
                elapsed_ns,
                res.token_count,
                res.comment_count,
                res.fault_count,
                res.checksum
            );
        }

        let rss = read_peak_rss_kib();
        println!("rss_kib={} sink={:016x}", rss, sink);
        return;
    }

    eprintln!("error: unknown mode");
    std::process::exit(2);
}
