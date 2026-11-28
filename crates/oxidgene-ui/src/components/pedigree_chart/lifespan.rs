//! The lifespan a card, a list and a tooltip print under a name.

use super::*;

/// Format a "birth-death" lifespan string from optional years.
///
/// Each year carries its own precision mark, GeneWeb-style, so a card reads
/// `ca 1849-< 1917` — "about 1849 to before 1917" — instead of flattening two
/// hedged dates into a pair of bare numbers that claim more than the records
/// do. See [`DateQualifier::short_prefix`]. A tree that writes event symbols
/// reads `* ca 1849 + < 1917` instead (see [`join_lifespan`]).
pub(crate) fn format_lifespan(
    dates: DateStyle,
    birth: Option<QualifiedYear>,
    death: Option<QualifiedYear>,
) -> String {
    join_lifespan(dates, birth, death, QualifiedYear::wide)
}

/// [`format_lifespan`] in the form that always spends one year per date.
///
/// A range gives up its far end here but keeps the `..`/`|` mark saying it is
/// one, so the card understates rather than misleads.
fn format_lifespan_narrow(
    dates: DateStyle,
    birth: Option<QualifiedYear>,
    death: Option<QualifiedYear>,
) -> String {
    join_lifespan(dates, birth, death, QualifiedYear::narrow)
}

/// The `birth-death` shape both forms share. A missing year keeps its dash:
/// "born then, and nothing is known after" is not the same as saying nothing.
///
/// With the tree's event symbols each year follows its own instead — `*` for
/// the birth, `+` for the death — which say which end a lone year is without
/// any dash.
fn join_lifespan(
    dates: DateStyle,
    birth: Option<QualifiedYear>,
    death: Option<QualifiedYear>,
    render: impl Fn(&QualifiedYear) -> String,
) -> String {
    if dates.symbols {
        let birth = birth.map(|b| format!("* {}", render(&b)));
        let death = death.map(|d| format!("+ {}", render(&d)));
        return birth.into_iter().chain(death).collect::<Vec<_>>().join(" ");
    }
    match (birth, death) {
        (Some(b), Some(d)) => format!("{}-{}", render(&b), render(&d)),
        (Some(b), None) => format!("{}-", render(&b)),
        (None, Some(d)) => format!("-{}", render(&d)),
        _ => String::new(),
    }
}

/// The widest lifespan that fits `max_width_px`, and the text for it.
///
/// Ranges are worth their width — "between 1691 and 1693" is a fact a card can
/// carry — but two of them run to 105.8px, past even the 175px card's 105px
/// text column, and a compact card only has 72px. So the wide form is used
/// when it fits and the narrow one when it does not, rather than compressing
/// glyphs to the point of illegibility. The tooltip always has the full text.
pub(super) fn fit_lifespan(
    dates: DateStyle,
    birth: Option<QualifiedYear>,
    death: Option<QualifiedYear>,
    max_width_px: f32,
    font_size_px: f32,
) -> String {
    let wide = format_lifespan(dates, birth, death);
    if crate::utils::estimate_text_width_px(&wide, font_size_px) <= max_width_px {
        return wide;
    }
    format_lifespan_narrow(dates, birth, death)
}

/// The lifespan spelled out for a tooltip — « Environ 1849 – Avant 1917 » —
/// so the terse marks on the card have somewhere to explain themselves.
///
/// Empty when neither year is qualified: a tooltip that only repeats the text
/// already on the card is noise, and an empty string is how the caller knows
/// to omit the `<title>` entirely.
pub(crate) fn lifespan_tooltip(
    i18n: &I18n,
    birth: Option<QualifiedYear>,
    death: Option<QualifiedYear>,
) -> String {
    if !matches!(birth, Some(y) if y.qualifier != DateQualifier::Exact)
        && !matches!(death, Some(y) if y.qualifier != DateQualifier::Exact)
    {
        return String::new();
    }
    let spell = |y: QualifiedYear| match (y.qualifier, y.year2) {
        (DateQualifier::Exact, _) => y.year.to_string(),
        // A range reads as one phrase — « Entre 1691 et 1693 » — rather than
        // as a qualifier stuck in front of a lone year.
        (DateQualifier::Between, Some(year2)) => format!(
            "{} {} {} {}",
            i18n.t("date_qualifier.between"),
            y.year,
            i18n.t("common.and"),
            year2
        ),
        (DateQualifier::Or, Some(year2)) => format!(
            "{} {} {}",
            y.year,
            i18n.t("date_qualifier.or").to_lowercase(),
            year2
        ),
        (q, _) => format!("{} {}", i18n.t(&format!("date_qualifier.{q}")), y.year),
    };
    match (birth, death) {
        (Some(b), Some(d)) => format!("{} \u{2013} {}", spell(b), spell(d)),
        (Some(b), None) => spell(b),
        (None, Some(d)) => spell(d),
        _ => String::new(),
    }
}

#[cfg(test)]
mod lifespan_tests {
    use super::super::cards::text_max_width;
    use super::*;

    /// The column and type size a classic full card gives its lifespan —
    /// what these cases have always been measured against.
    const CLASSIC_FULL_COLUMN: f32 = PedigreeTheme::CLASSIC.card.text_max_width_full;
    const CLASSIC_DATE_PX: f32 = PedigreeTheme::CLASSIC.card.date_font_px;

    fn y(year: i32, qualifier: DateQualifier) -> Option<QualifiedYear> {
        Some(QualifiedYear::new(year, qualifier))
    }

    /// The card for the person this feature was modelled on: born about 1849,
    /// died before 5 August 1917. Geneanet draws `ca 1849-< 1917`; so do we.
    #[test]
    fn a_card_hedges_each_year_independently() {
        assert_eq!(
            format_lifespan(
                DateStyle::DEFAULT,
                y(1849, DateQualifier::About),
                y(1917, DateQualifier::Before)
            ),
            "ca 1849-< 1917"
        );
    }

    /// A missing year keeps its dash — the card still says "and then nothing
    /// is known", which is different from saying nothing at all.
    #[test]
    fn a_half_known_life_keeps_its_dash() {
        assert_eq!(
            format_lifespan(DateStyle::DEFAULT, y(1907, DateQualifier::Before), None),
            "< 1907-"
        );
        assert_eq!(
            format_lifespan(DateStyle::DEFAULT, y(1912, DateQualifier::After), None),
            "> 1912-"
        );
        assert_eq!(
            format_lifespan(DateStyle::DEFAULT, None, y(1940, DateQualifier::Exact)),
            "-1940"
        );
        assert_eq!(format_lifespan(DateStyle::DEFAULT, None, None), "");
    }

    /// A tree that writes event symbols puts each year behind its own, so a
    /// lone year needs no dash to say which end of the life it is.
    #[test]
    fn event_symbols_name_each_end_of_a_life() {
        let symbols = DateStyle {
            symbols: true,
            ..DateStyle::DEFAULT
        };
        assert_eq!(
            format_lifespan(
                symbols,
                y(1849, DateQualifier::About),
                y(1917, DateQualifier::Before)
            ),
            "* ca 1849 + < 1917"
        );
        assert_eq!(
            format_lifespan(symbols, y(1849, DateQualifier::Exact), None),
            "* 1849"
        );
        assert_eq!(
            format_lifespan(symbols, None, y(1917, DateQualifier::Exact)),
            "+ 1917"
        );
        assert_eq!(format_lifespan(symbols, None, None), "");
    }

    /// Exact dates are the common case and must stay exactly as they were
    /// before qualifiers existed — no stray space, no mark.
    #[test]
    fn exact_years_are_unchanged() {
        assert_eq!(
            format_lifespan(
                DateStyle::DEFAULT,
                y(1879, DateQualifier::Exact),
                y(1940, DateQualifier::Exact)
            ),
            "1879-1940"
        );
    }

    fn range(from: i32, to: i32, qualifier: DateQualifier) -> Option<QualifiedYear> {
        Some(QualifiedYear {
            year: from,
            qualifier,
            year2: Some(to),
        })
    }

    /// A range is a fact the card can carry: "between 1691 and 1693" says more
    /// than either year alone, so both are drawn when there is room.
    #[test]
    fn a_range_shows_both_of_its_years() {
        assert_eq!(
            format_lifespan(
                DateStyle::DEFAULT,
                None,
                range(1691, 1693, DateQualifier::Between)
            ),
            "-1691..1693"
        );
        assert_eq!(
            format_lifespan(
                DateStyle::DEFAULT,
                None,
                range(1691, 1693, DateQualifier::Or)
            ),
            "-1691|1693"
        );
    }

    /// Two ranges measure 105.8px, past even the full card's 105px column, so
    /// the pair degrades to the marks rather than being squeezed unreadably.
    /// One range fits everywhere.
    #[test]
    fn a_lifespan_degrades_when_the_range_will_not_fit() {
        let both = (
            range(1691, 1693, DateQualifier::Between),
            range(1745, 1750, DateQualifier::Between),
        );
        assert_eq!(
            fit_lifespan(
                DateStyle::DEFAULT,
                both.0,
                both.1,
                CLASSIC_FULL_COLUMN,
                CLASSIC_DATE_PX
            ),
            ".. 1691-.. 1745",
            "two ranges do not fit the full card and lose their far ends"
        );

        // A single range is 49.8px — comfortable on both card widths.
        let one = range(1691, 1693, DateQualifier::Between);
        assert_eq!(
            fit_lifespan(
                DateStyle::DEFAULT,
                None,
                one,
                CLASSIC_FULL_COLUMN,
                CLASSIC_DATE_PX
            ),
            "-1691..1693"
        );
        assert_eq!(
            fit_lifespan(
                DateStyle::DEFAULT,
                None,
                one,
                text_max_width(true, &PedigreeTheme::CLASSIC),
                CLASSIC_DATE_PX
            ),
            "-1691..1693"
        );
    }

    /// The narrow form still says *that* it is a range, so a reader is never
    /// told a hedged date is exact — only that the card ran out of room.
    #[test]
    fn the_narrow_form_keeps_the_mark() {
        let y = range(1691, 1693, DateQualifier::Between).unwrap();
        assert_eq!(y.wide(), "1691..1693");
        assert_eq!(y.narrow(), ".. 1691");
    }

    /// The tooltip is injected as markup, and the marks it sits beside are
    /// `<` and `>`. Unescaped, `< 1917` would be swallowed as a bogus tag and
    /// the card would silently lose its death year.
    #[test]
    fn the_marks_survive_being_written_as_markup() {
        assert_eq!(escape_xml("ca 1849-< 1917"), "ca 1849-&lt; 1917");
        assert_eq!(escape_xml("> 1912-"), "&gt; 1912-");
        assert_eq!(escape_xml("1879-1940"), "1879-1940");
    }

    /// The tooltip exists to explain the marks, so it stays empty when there
    /// is nothing to explain rather than restating the card.
    #[test]
    fn the_tooltip_is_silent_on_exact_dates() {
        let i18n = I18n::new(crate::i18n::Language::english());
        assert_eq!(
            lifespan_tooltip(
                &i18n,
                y(1879, DateQualifier::Exact),
                y(1940, DateQualifier::Exact)
            ),
            ""
        );
        assert_eq!(
            lifespan_tooltip(
                &i18n,
                y(1849, DateQualifier::About),
                y(1917, DateQualifier::Before)
            ),
            "About 1849 \u{2013} Before 1917"
        );
    }

    /// A range reads as one phrase in the tooltip, which is where the far end
    /// the card had to drop comes back.
    #[test]
    fn the_tooltip_spells_out_a_range() {
        let i18n = I18n::new(crate::i18n::Language::english());
        assert_eq!(
            lifespan_tooltip(&i18n, None, range(1691, 1693, DateQualifier::Between)),
            "Between 1691 and 1693"
        );
        assert_eq!(
            lifespan_tooltip(&i18n, None, range(1691, 1693, DateQualifier::Or)),
            "1691 or 1693"
        );
    }
}
