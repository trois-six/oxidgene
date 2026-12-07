//! The join key between a Geneanet media reference and a `.gw` export.
//!
//! GeneWeb has no surrogate identifier for a person: someone *is* the triple
//! (surname, first name, occurrence). Geneanet's media API hands that triple
//! back as `reference_extra_geneweb.ref`, written `surname|firstname|occ` in a
//! folded form — lowercase, unaccented, with `_` and `-` turned into spaces,
//! and the occurrence left empty when it is zero:
//!
//! ```text
//! SURNAME_A Renée               → surname_a|renee|
//! LE SURNAME Georges_Auguste       → le surname|georges auguste|
//! Jean-Marie                   → jean marie
//! SURNAME_B Charles.1    → surname_b|charles|1
//! ```
//!
//! Reproducing that folding exactly is what lets the two sides meet.

use oxidgene_core::search::{Separator, fold_text};

/// Builds the Geneanet-style key for a person.
pub fn geneanet_key(surname: &str, first_name: &str, occ: u32) -> String {
    let occurrence = if occ == 0 {
        String::new()
    } else {
        occ.to_string()
    };

    format!("{}|{}|{occurrence}", fold(surname), fold(first_name))
}

/// The key an import records as a person's Geneanet identity
/// (docs/geneanet-sync.md §4), or `None` for a person GeneWeb does not name:
/// one whose surname or first name is `?`, whom GeneWeb tells apart by their
/// index in the base alone, and whom no key would find again.
pub fn identity_key(surname: &str, first_name: &str, occ: u32) -> Option<String> {
    let unknown = |name: &str| name.trim() == "?";
    (!unknown(surname) && !unknown(first_name)).then(|| geneanet_key(surname, first_name, occ))
}

/// A person's GeneWeb key as the synchronisation handles it: the folded
/// surname `n`, the folded first name `p` and the occurrence `oc`, written
/// `n|p|oc` as [`geneanet_key`] writes it (an occurrence of zero left
/// empty), which is the form `geneanet_identity.remote_key` stores.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RemoteKey {
    /// The folded surname.
    pub n: String,
    /// The folded first name.
    pub p: String,
    /// The occurrence number.
    pub oc: u32,
}

impl RemoteKey {
    /// The key of a person GeneWeb names, from their names as written; `None`
    /// for one it does not (see [`identity_key`]).
    pub fn named(surname: &str, first_name: &str, occ: u32) -> Option<Self> {
        identity_key(surname, first_name, occ)?;
        Some(Self::folded(surname, first_name, occ))
    }

    /// The key of names Geneanet already folded (the histories' `n` and `p`,
    /// a graph node's): folded again, which leaves a folded name as it is
    /// and evens out any difference between GeneWeb's folding and ours.
    pub fn folded(n: &str, p: &str, oc: u32) -> Self {
        Self {
            n: fold(n),
            p: fold(p),
            oc,
        }
    }

    /// Reads the `n|p|oc` form back; `None` when it is not one.
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('|');
        let (n, p, oc) = (parts.next()?, parts.next()?, parts.next()?);
        if parts.next().is_some() {
            return None;
        }
        let oc = if oc.is_empty() { 0 } else { oc.parse().ok()? };
        Some(Self {
            n: n.to_owned(),
            p: p.to_owned(),
            oc,
        })
    }
}

impl std::fmt::Display for RemoteKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}|{}|", self.n, self.p)?;
        if self.oc != 0 {
            write!(f, "{}", self.oc)?;
        }
        Ok(())
    }
}

/// Folds a name the way Geneanet does before putting it in a reference: the
/// application's own folding (`oxidgene_core::search::fold_text`), with
/// Geneanet's word breaks. GeneWeb writes spaces as `_` in a .gw file, and
/// Geneanet also reads a hyphen and an apostrophe as breaks, so `Jean-Marie`
/// folds to `jean marie` and `D'SURNAME_C` to `d surname c`; any other
/// punctuation stays in the key as written.
fn fold(name: &str) -> String {
    fold_text(name, |c| {
        if matches!(c, '_' | '-' | '\'' | '\u{2019}') {
            Separator::Break
        } else {
            Separator::Keep
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_the_forms_observed_on_the_live_api() {
        // Every expectation here was read off a real reference payload.
        assert_eq!(geneanet_key("BRANCH_A", "Renée", 0), "branch a|renee|");
        assert_eq!(
            geneanet_key("LE SURNAME", "Georges_Auguste", 0),
            "le surname|georges auguste|"
        );
        assert_eq!(geneanet_key("BRANCH_B", "Charles", 1), "branch b|charles|1");
    }

    #[test]
    fn a_hyphen_is_a_word_break() {
        // This one cost a failed join on the first attempt: Geneanet folds
        // `Jean-Marie` to `jean marie`, not `jean-marie`.
        assert_eq!(geneanet_key("X", "Jean-Marie", 0), "x|jean marie|");
    }

    #[test]
    fn an_apostrophe_is_a_word_break() {
        // Found by the last unjoined reference on a 10 254-person tree:
        // `D'SURNAME_C` is `d surname c` on Geneanet, with
        // a space where the apostrophe was — not `d'surname_c` and not `dsurnamec`.
        assert_eq!(geneanet_key("D'SURNAME_C", "X", 0), "d surname c|x|");
        // Typographic apostrophes fold the same way.
        assert_eq!(fold("O\u{2019}Brien"), "o brien");
    }

    #[test]
    fn strips_accents_without_losing_the_letter() {
        assert_eq!(fold("Renée"), "renee");
        assert_eq!(fold("Léa"), "lea");
        assert_eq!(fold("Müller"), "muller");
        assert_eq!(fold("Rosé Amélie"), "rose amelie");
    }

    #[test]
    fn folds_letters_that_nfd_cannot_decompose() {
        // These have no combining-mark decomposition, so NFD alone leaves them
        // intact and the join would silently miss.
        assert_eq!(fold("Michał"), "michal");
        assert_eq!(fold("Søren"), "soren");
        assert_eq!(fold("Weiß"), "weiss");
        assert_eq!(fold("Ærø"), "aero");
    }

    #[test]
    fn collapses_the_whitespace_substitutions_produce() {
        assert_eq!(fold("Jean--Marie"), "jean marie");
        assert_eq!(fold("  Jean _ Marie  "), "jean marie");
        assert_eq!(fold("Jean_-_Marie"), "jean marie");
    }

    #[test]
    fn an_occurrence_of_zero_leaves_the_field_empty() {
        // Geneanet writes a trailing `|` rather than `|0`.
        assert!(geneanet_key("a", "b", 0).ends_with('|'));
        assert_eq!(geneanet_key("a", "b", 0), "a|b|");
        assert_eq!(geneanet_key("a", "b", 12), "a|b|12");
    }

    #[test]
    fn an_empty_name_does_not_panic() {
        assert_eq!(geneanet_key("", "", 0), "||");
        assert_eq!(fold("   "), "");
    }

    #[test]
    fn the_anonymous_person_folds_to_the_key_geneanet_uses() {
        // `? ?` in a .gw becomes `nn` on Geneanet's side; these are never
        // joinable anyway, but the key must not blow up.
        assert_eq!(geneanet_key("?", "?", 0), "?|?|");
    }

    #[test]
    fn a_remote_key_writes_and_reads_the_identity_form() {
        let key = RemoteKey::named("BRANCH_A", "Jean-Marie", 2).expect("named");
        assert_eq!(key.to_string(), "branch a|jean marie|2");
        assert_eq!(RemoteKey::parse("branch a|jean marie|2"), Some(key));
        let zero = RemoteKey::folded("branch a", "person a", 0);
        assert_eq!(zero.to_string(), "branch a|person a|");
        assert_eq!(RemoteKey::parse("branch a|person a|"), Some(zero));
        assert_eq!(RemoteKey::parse("a|b"), None);
        assert_eq!(RemoteKey::parse("a|b|c"), None);
        assert_eq!(RemoteKey::named("?", "person a", 0), None);
    }

    #[test]
    fn an_unknown_person_has_no_identity_key() {
        assert_eq!(identity_key("?", "?", 0), None);
        assert_eq!(identity_key("BRANCH_A", "?", 1), None);
        assert_eq!(identity_key("?", "person_a", 0), None);
        assert_eq!(
            identity_key("BRANCH_A", "person_a", 2).as_deref(),
            Some("branch a|person a|2")
        );
    }
}
