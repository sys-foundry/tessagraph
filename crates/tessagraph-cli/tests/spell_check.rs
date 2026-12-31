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

#[test]
fn every_item_file_and_every_word_form_is_read() {
    let dir = std::env::temp_dir().join(format!("tg-spell-forms-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("items/REQ/000")).expect("dir");
    std::fs::create_dir_all(dir.join(".tessagraph")).expect("dir");
    std::fs::write(dir.join(".tessagraph/spell.dic"), "Café\n").expect("dictionary");
    // Windows line ends, `...` as the closing line, an accent in two characters.
    std::fs::write(
        dir.join("items/REQ/000/REQ-0001.md"),
        "\u{feff}---\r\nid: REQ-0001\r\ntitle: hiddenword\r\n...\r\n\r\nThe cafe\u{301} and the café, not the thé.\r\n",
    )
    .expect("item");
    let mut out: Vec<u8> = Vec::new();
    assert_eq!(spell::run(&dir, &mut out, 20).expect("spell"), 1);
    let report = String::from_utf8_lossy(&out).to_string();
    assert!(report.contains("REQ-0001.md: thé"), "{report}");
    std::fs::remove_dir_all(&dir).ok();
}
