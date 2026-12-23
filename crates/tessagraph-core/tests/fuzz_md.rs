//! Fuzzing léger, exécutable sur la chaîne **stable** (`cargo test`).
//!
//! `fuzz/` contient la cible libFuzzer (nightly) ; ce fichier donne une couverture
//! équivalente en CI stable : entrées pseudo-aléatoires déterministes + corpus de
//! régression. Le bug de frontière de caractère corrigé en 1.12.0 (troncature de
//! « ≤ » qui paniquait) a été trouvé par un test aléatoire de ce type.

// Crates de tests : unwrap/expect/panic y sont des mécanismes normaux ; les
// modulo/indexations ci-dessous sont bornés (RNG interne, TOKENS const) — dette
// ANSSI documentée dans MIGRATION_TESSAGRAPH.md.
#![allow(
    clippy::expect_used,
    clippy::panic,
    clippy::unwrap_used,
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing
)]
//!
//! Invariants vérifiés, pour chaque entrée : aucun panic, sortie déterministe,
//! croissance bornée, et Markdown produit ré-ingérable sans panic.

use std::collections::HashSet;
use tessagraph_core::md;

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn below(&mut self, n: usize) -> usize {
        usize::try_from(self.next() % (n as u64)).unwrap_or_default()
    }
}

const TOKENS: &[&str] = &[
    "# ", "## ", "- ", "1. ", "> ", "|", " | ", "---", "```", "`", "**", "*", "_", "[", "]", "(", ")", "\n",
    "\n\n", "\r\n", "é", "≤", "±", "中", "→", "$", "@", "#", "\\", "\"", "'", "SRS-0001", "REQ-0001", "  ",
    "\t", "a", "ABC", "0", "42", "%", "~", "<", ">",
];

fn known() -> HashSet<String> {
    ["SRS-0001", "REQ-0001", "TR-0001", "TEST-0001"]
        .iter()
        .map(|s| s.to_string())
        .collect()
}

fn exercise(input: &str, known: &HashSet<String>) {
    let first = md::to_typst(input, known);
    let second = md::to_typst(input, known);
    assert_eq!(first, second, "rendu Typst non déterministe pour {input:?}");

    let bound = input.len() * 16 + 8192;
    assert!(
        first.len() <= bound,
        "croissance non bornée : {} octets d'entrée -> {} de sortie (borne {bound})",
        input.len(),
        first.len()
    );

    let round = md::to_typst(&first, known);
    assert!(round.len() <= first.len() * 16 + 8192, "seconde passe non bornée");

    let _html = md::to_html(input);
    let _escaped = md::typst_str(input);
}

#[test]
fn corpus_de_regression() {
    let known = known();
    let cases = [
        "",
        "\n",
        "# Titre\n",
        "| a | b |\n|---|---|\n| 1 | 2 |\n",
        "| a | b |\n\n| 1 | 2 |\n\n: Légende (tab: T1)\n",
        "Un ≤ et un ± dans une phrase.",
        "ligne1\r\nligne2\r\n",
        "```\ncode non fermé",
        "**gras non fermé",
        "[lien](SRS-0001)",
        "| a `|` b |",
    ];
    for c in cases {
        exercise(c, &known);
    }
    exercise(&format!("{}texte", "> ".repeat(300)), &known);
    exercise(&format!("{}texte", "- ".repeat(300)), &known);
    exercise(&"#".repeat(5000), &known);
    exercise(&"|".repeat(4000), &known);
}

#[test]
fn entrees_pseudo_aleatoires() {
    let known = known();
    for seed in 1..=48u64 {
        let mut rng = Rng::new(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        for _ in 0..120 {
            let n = rng.below(60);
            let mut input = String::new();
            for _ in 0..n {
                input.push_str(TOKENS[rng.below(TOKENS.len())]);
            }
            exercise(&input, &known);
        }
    }
}
