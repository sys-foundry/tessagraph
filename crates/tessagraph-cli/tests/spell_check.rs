#![allow(clippy::unwrap_used, clippy::expect_used)]

//! spell — unknown words in item bodies are reported; the YAML front
//! matter is not scanned.

#[path = "../src/spell.rs"]
mod spell;

#[test]
fn unknown_words_reported_front_matter_skipped() {
    let dir = std::env::temp_dir().join(format!("tg-spell-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("items")).expect("spell test");
    std::fs::write(
        dir.join("items/REQ-0001.md"),
        "---\nid: REQ-0001\nkind: requirement\n---\n\nThe systeme must brake quikly.\n",
    )
    .expect("spell test");
    let mut out: Vec<u8> = Vec::new();
    let n = spell::run(&dir, &mut out, 20).expect("spell test");
    let s = String::from_utf8_lossy(&out).to_string();
    assert!(s.contains("quikly"), "expected quikly in the report: {s}");
    assert!(!s.contains("kind"), "front matter must not be scanned: {s}");
    assert!(n >= 1);
    std::fs::remove_dir_all(&dir).ok();
}
