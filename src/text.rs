//! Teks antarmuka: kata bersama dari `ruztpi-text` ditambah kata khusus rfm di `lang/*.txt`.
use ruztpi_text::Catalog;

static TEXT: Catalog = Catalog::new(&[("id", include_str!("../lang/id.txt")), ("en", include_str!("../lang/en.txt"))]);

/// Teks untuk `key` dalam bahasa sistem. Akhiran `...` pada kunci dipindahkan ke hasil.
pub fn t(key: &'static str) -> String {
    match key.strip_suffix("...") {
        Some(k) => format!("{}...", TEXT.t(k)),
        None => TEXT.t(key).to_string(),
    }
}

/// Teks dengan `{0}`, `{1}`, ... diisi.
pub fn tf(key: &'static str, args: &[&str]) -> String {
    ruztpi_text::fill(&t(key), args)
}

/// Teks tanpa penanda `&` huruf pintas.
pub fn tp(key: &'static str) -> String {
    ruztpi_text::plain(&t(key))
}
