//! A person's occupations as one text and back.
//!
//! GEDCOM and GeneWeb hold a person's occupations as one string, several
//! joined by commas (`#occu`, a single `OCCU`); OxidGene holds one
//! occupation fact per profession. An import splits the string here, the
//! GeneWeb export and the Geneanet synchronisation join the facts back
//! here, so that a string read, split and joined again is the same string.

/// The professions of an occupation string: split on commas, trimmed, the
/// empty ones dropped, each with its first letter upper case and the rest
/// as written.
pub fn split(text: &str) -> Vec<String> {
    text.split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(capitalized)
        .collect()
}

/// Professions as one occupation string, joined by `", "`; `None` when
/// there is none.
pub fn join<S: AsRef<str>>(professions: &[S]) -> Option<String> {
    let parts: Vec<&str> = professions
        .iter()
        .map(|part| part.as_ref().trim())
        .filter(|part| !part.is_empty())
        .collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}

/// An occupation string as the split facts join back: what two strings
/// are compared as.
pub fn normalized(text: &str) -> Option<String> {
    join(&split(text))
}

/// `value` with its first letter upper case and the rest as written.
fn capitalized(value: &str) -> String {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::{join, normalized, split};

    #[test]
    fn a_string_split_and_joined_is_the_same_string() {
        assert_eq!(split("ploughman,  weaver ,,"), ["Ploughman", "Weaver"]);
        assert_eq!(
            join(&["Ploughman", "Weaver"]).as_deref(),
            Some("Ploughman, Weaver")
        );
        assert_eq!(
            normalized("ploughman,weaver").as_deref(),
            Some("Ploughman, Weaver")
        );
        assert_eq!(normalized(" , "), None);
        assert_eq!(join::<&str>(&[]), None);
        let once = normalized("élève, x-ray tech").unwrap();
        assert_eq!(normalized(&once).as_deref(), Some(once.as_str()));
    }
}
