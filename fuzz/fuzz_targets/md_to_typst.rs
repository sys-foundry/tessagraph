//! libFuzzer target of the Markdown -> Typst converter.
//!
//!     cargo +nightly fuzz run md_to_typst -- -max_total_time=300
#![no_main]

use libfuzzer_sys::fuzz_target;
use std::collections::HashSet;

fuzz_target!(|data: &[u8]| {
    let Ok(input) = std::str::from_utf8(data) else {
        return;
    };
    let known: HashSet<String> = ["SRS-0001", "REQ-0001", "TR-0001"]
        .iter()
        .map(|s| s.to_string())
        .collect();

    let once = tessagraph_core::md::to_typst(input, &known);
    let twice = tessagraph_core::md::to_typst(input, &known);
    assert_eq!(once, twice, "non-deterministic rendering");

    assert!(
        once.len() <= input.len() * 16 + 8192,
        "unbounded growth: {} -> {}",
        input.len(),
        once.len()
    );

    let _ = tessagraph_core::md::to_html(input);
    let _ = tessagraph_core::md::typst_str(input);
});
