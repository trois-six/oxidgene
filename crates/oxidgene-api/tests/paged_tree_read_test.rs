//! The statistics, the anomalies and the potential duplicates of a tree
//! the cache would not keep, read a page of rows at a time
//! (docs/architecture.md §4.1, "Tree-wide reads"), are those of the same
//! tree read whole: two API processes over one database, one with the
//! default cache, the other with a budget of nothing and pages of two
//! persons, so that every family, every pair and every lineage of the
//! fictitious tree crosses page boundaries.

use crate::common;

use axum::Router;
use axum::http::Method;
use common::{import_gedcom, new_tree, offline, ok, setup_db, test_media_root};
use oxidgene_api::{AppState, build_router};
use oxidgene_service::profile::TreeProjections;
use oxidgene_service::tree_cache::{CacheSettings, DEFAULT_IDLE};

/// A fictitious tree with something for every figure: unions, a divorce,
/// a remarriage, occupations, dated and undated persons, places; anomalies
/// (a death before a birth, a child born before a parent, a divorce before
/// the marriage, a person too old to be alive, a parent too young); and
/// homonyms born the same day, far apart in the file and so in the pages.
const GEDCOM: &str = "0 HEAD
1 GEDC
2 VERS 5.5.1
2 FORM LINEAGE-LINKED
1 CHAR UTF-8
0 @I1@ INDI
1 NAME Aldric /Fernhollow/
1 SEX M
1 BIRT
2 DATE 12 MAR 1800
2 PLAC Northfield, Shire
1 DEAT
2 DATE 4 JUN 1870
2 PLAC Northfield, Shire
1 OCCU Miller
1 FAMS @F1@
0 @I2@ INDI
1 NAME Brenna /Stillwater/
1 SEX F
1 BIRT
2 DATE 1805
2 PLAC Eastmere, Shire
1 DEAT
2 DATE 1802
1 FAMS @F1@
0 @I3@ INDI
1 NAME Cedric /Fernhollow/
1 SEX M
1 BIRT
2 DATE 1790
2 PLAC Northfield, Shire
1 FAMC @F1@
0 @I4@ INDI
1 NAME Dalia /Fernhollow/
1 SEX F
1 BIRT
2 DATE 15 JAN 1830
2 PLAC Northfield, Shire
1 OCCU Weaver
1 FAMC @F1@
1 FAMS @F3@
0 @I5@ INDI
1 NAME Edwin /Marrowby/
1 SEX M
1 BIRT
2 DATE ABT 1700
1 OCCU Miller
1 FAMS @F2@
0 @I6@ INDI
1 NAME Fenna /Marrowby/
1 SEX F
1 BIRT
2 DATE 2 FEB 1702
2 PLAC Westholm, Shire
1 DEAT
2 DATE 9 SEP 1790
1 FAMS @F2@
1 FAMS @F4@
0 @I7@ INDI
1 NAME Garrick /Thornbury/
1 SEX M
1 BIRT
2 DATE 1710
1 DEAT
2 DATE 1780
1 FAMS @F4@
0 @I8@ INDI
1 NAME Hollis /Marrowby/
1 SEX M
1 BIRT
2 DATE 1712
1 FAMC @F2@
0 @I9@ INDI
1 NAME Ivy /Marrowby/
1 SEX F
1 BIRT
2 DATE 1735
1 FAMC @F2@
0 @I10@ INDI
1 NAME Joss /Kettleby/
1 SEX M
1 BIRT
2 DATE 1828
2 PLAC Eastmere, Shire
1 FAMS @F3@
0 @I11@ INDI
1 NAME Kestrel /Kettleby/
1 SEX F
1 BIRT
2 DATE 3 OCT 1850
1 FAMC @F3@
0 @I12@ INDI
1 NAME Linnet /Kettleby/
1 SEX U
0 @I13@ INDI
1 NAME Aldric /Fernhollow/
1 SEX M
1 BIRT
2 DATE 12 MAR 1800
2 PLAC Northfield, Shire
1 DEAT
2 DATE 1870
0 @I14@ INDI
1 NAME Dalia /Fernholow/
1 SEX F
1 BIRT
2 DATE 1830
2 PLAC Northfield, Shire
0 @I15@ INDI
1 NAME Kestrel /Kettleby/
1 SEX F
1 BIRT
2 DATE 3 OCT 1850
0 @F1@ FAM
1 HUSB @I1@
1 WIFE @I2@
1 MARR
2 DATE 20 APR 1825
2 PLAC Northfield, Shire
1 CHIL @I3@
1 CHIL @I4@
0 @F2@ FAM
1 HUSB @I5@
1 WIFE @I6@
1 MARR
2 DATE 1711
1 DIV
2 DATE 1705
1 CHIL @I8@
1 CHIL @I9@
0 @F3@ FAM
1 HUSB @I10@
1 WIFE @I4@
1 MARR
2 DATE 7 JUL 1849
2 PLAC Eastmere, Shire
1 CHIL @I11@
0 @F4@ FAM
1 HUSB @I7@
1 WIFE @I6@
1 MARR
2 DATE 1740
0 TRLR
";

/// The pages compared, over the whole tree.
const PAGES: &[&str] = &[
    "/statistics?lang=en",
    "/statistics?lang=fr&approximate=true",
    "/anomalies",
    "/duplicates",
];

/// An API process over `db` with `settings` for its cache, and its state.
fn process(
    db: &oxidgene_db::sea_orm::DatabaseConnection,
    settings: CacheSettings,
) -> (AppState, Router) {
    let state = offline(AppState::new(db.clone(), test_media_root())).with_cache(settings);
    (state.clone(), build_router(state))
}

#[tokio::test]
async fn a_tree_read_by_pages_gives_what_it_gives_read_whole() {
    let db = setup_db().await;
    let (_, whole) = process(&db, CacheSettings::default());
    let (paged_state, paged) = process(&db, CacheSettings::shared(0, DEFAULT_IDLE));
    paged_state.profiles.set_page_rows(2);
    let tree = new_tree(&whole, "Pages").await;
    import_gedcom(&whole, &db, &tree, GEDCOM).await;
    let tree_id = tree.parse().unwrap();
    assert!(matches!(
        paged_state
            .profiles
            .tree_projections(tree_id)
            .await
            .unwrap(),
        TreeProjections::Paged(_)
    ));

    for page in PAGES {
        let uri = format!("/api/v1/trees/{tree}{page}");
        let expected = ok(&whole, Method::GET, &uri, None).await;
        let read = ok(&paged, Method::GET, &uri, None).await;
        assert_eq!(read, expected, "{page}");
    }
    let duplicates = ok(
        &whole,
        Method::GET,
        &format!("/api/v1/trees/{tree}/duplicates"),
        None,
    )
    .await;
    assert!(duplicates["count"].as_i64() >= Some(3), "{duplicates}");
    let anomalies = ok(
        &whole,
        Method::GET,
        &format!("/api/v1/trees/{tree}/anomalies"),
        None,
    )
    .await;
    assert!(
        anomalies["rules"].as_array().map_or(0, Vec::len) >= 5,
        "{anomalies}"
    );
}
