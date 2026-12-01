//! The Geneanet import (docs/api.md, Geneanet import).

use serde::{Deserialize, Serialize};

/// Which bytes an import is asked to keep for each medium.
///
/// The two are not variations on one pipeline; they need different things from
/// the user. Originals need the data archives — a separate Geneanet request,
/// an email, and several gigabytes of ZIP — and reach for the network only for
/// what those archives cannot account for. Renditions need nothing but the
/// login: every page is taken from Geneanet's own largest per-page variant.
///
/// `normal` is provenance-unknown (see
/// `docs/geneanet-media-import.md` §4): sometimes the uploaded
/// bytes, more often a re-encoding, and always a JPEG where the deposit was a
/// PDF. That is the trade this makes, and it is the default because it is the
/// only path a user with no data archive can take at all.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::Enum),
    graphql(name = "GqlGeneanetMediaFidelity")
)]
#[serde(rename_all = "snake_case")]
pub enum MediaFidelity {
    /// Geneanet's `normal` rendition of every page. No archives, no byte-length
    /// match, no perceptual match — one fetch per view and nothing to reconcile.
    #[default]
    Renditions,
    /// The uploaded files: from the data archives wherever a byte length or a
    /// content match lands, downloaded from the deposit otherwise.
    Originals,
}

impl MediaFidelity {
    /// Whether the archives take part in this import at all.
    ///
    /// Also what says whether they are worth staging: a caller that sends
    /// archive paths with `Renditions` would otherwise have gigabytes copied
    /// into job storage for a run that never opens them.
    #[must_use]
    pub const fn uses_archives(self) -> bool {
        matches!(self, Self::Originals)
    }
}
