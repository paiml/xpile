//! Pins `FfiManifest::register` on its own: the entry it is given is appended
//! to `entries`, the entries already there stay in place, and the stored entry
//! keeps all six of its fields as they were given.

use xpile_ffi_manifest::{FfiEntry, FfiManifest};
use xpile_meta_hir::SourceLang;

fn entry(symbol: &str, shim_id: &str) -> FfiEntry {
    FfiEntry {
        symbol: symbol.to_string(),
        from_lang: SourceLang::Python,
        to_lang: SourceLang::C,
        source_signature: format!("{symbol}(int) -> int"),
        rust_shim_signature: format!("fn {symbol}(/* {symbol}(int) -> int */)"),
        shim_id: shim_id.to_string(),
    }
}

#[test]
fn register_appends_entries_in_call_order() {
    let mut manifest = FfiManifest::new();
    manifest.register(entry("alpha", "shim_a"));
    manifest.register(entry("beta", "shim_b"));

    let symbols: Vec<&str> = manifest.entries.iter().map(|e| e.symbol.as_str()).collect();
    assert_eq!(symbols, vec!["alpha", "beta"]);
}

#[test]
fn register_keeps_both_entries_when_a_symbol_is_repeated() {
    let mut manifest = FfiManifest::new();
    manifest.register(entry("alpha", "shim_a"));
    manifest.register(entry("alpha", "shim_b"));

    assert_eq!(manifest.entries.len(), 2);
    assert_eq!(manifest.entries[0].shim_id, "shim_a");
    assert_eq!(manifest.entries[1].shim_id, "shim_b");
}

#[test]
fn register_stores_all_six_fields_as_given() {
    let mut manifest = FfiManifest::new();
    manifest.register(entry("gamma", "shim_g"));

    assert_eq!(manifest.entries.len(), 1);
    let stored = &manifest.entries[0];
    assert_eq!(stored.symbol, "gamma");
    assert_eq!(stored.from_lang, SourceLang::Python);
    assert_eq!(stored.to_lang, SourceLang::C);
    assert_eq!(stored.source_signature, "gamma(int) -> int");
    assert_eq!(
        stored.rust_shim_signature,
        "fn gamma(/* gamma(int) -> int */)"
    );
    assert_eq!(stored.shim_id, "shim_g");
}
