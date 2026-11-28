//! The streamed import gives what a file holds whatever the batches and the
//! order of its records.

use super::*;

/// The rows of `result`, as the export writes them back, and what it
/// keeps: two imports of one file differ by their ids alone when these
/// are equal.
fn written(result: &ImportResult) -> (Vec<String>, Vec<String>, [usize; 8]) {
    let options = crate::export::ExportOptions {
        choices: crate::export::ExportChoices::default(),
        target: crate::export::ExportTarget::Gedcom,
        self_person_id: None,
        submitter: crate::export::SubmitterSettings::default(),
    };
    let gedcom = crate::export::export_gedcom(&result.records(), &options)
        .expect("exports")
        .gedcom;
    // The records, each without its xrefs and timestamps — the order the
    // rows were made in numbers them — in one order.
    let mut records: Vec<String> = gedcom.split("\n0 ").map(anonymous).collect();
    records.sort();
    let mut kept: Vec<String> = result
        .kept
        .iter()
        .map(|row| anonymous(&row.nodes))
        .collect();
    kept.sort();
    let counts = [
        result.persons.len(),
        result.events.len(),
        result.notes.len(),
        result.citations.len(),
        result.media.len(),
        result.media_links.len(),
        result.places.len(),
        result.warnings.len(),
    ];
    (records, kept, counts)
}

/// `text` without the xrefs it writes (`@R2@`) and the times it writes
/// (`2026-11-27T20:47:46.977216875Z`).
fn anonymous(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '@' && chars.peek().is_some_and(char::is_ascii_alphabetic) {
            for next in chars.by_ref() {
                if next == '@' {
                    break;
                }
            }
            out.push_str("@@");
        } else {
            out.push(c);
        }
    }
    out.split('"')
        .map(|piece| {
            let is_time =
                piece.len() > 20 && piece.ends_with('Z') && piece.as_bytes().get(10) == Some(&b'T');
            let is_id = Uuid::parse_str(piece).is_ok();
            if is_time {
                "T"
            } else if is_id {
                "U"
            } else {
                piece
            }
        })
        .collect::<Vec<_>>()
        .join("\"")
}

/// Converted one record per batch, a file gives what it gives in one
/// batch: no record depends on the batch it is read in.
#[test]
fn a_file_converted_one_record_at_a_time_imports_as_it_does_whole() {
    for file in [
        include_bytes!("../../../tests/fixtures/conformance/maximal551.ged").as_slice(),
        include_bytes!("../../../tests/fixtures/conformance/full551.ged").as_slice(),
        include_bytes!("../../../tests/fixtures/conformance/full70.ged").as_slice(),
        include_bytes!("../../../tests/fixtures/conformance/extensions70.ged").as_slice(),
    ] {
        let tree_id = Uuid::now_v7();
        let whole = collect_chunked(&mut BytesSource(file), tree_id, CHUNK_RECORDS, true)
            .expect("reads")
            .result;
        let one_by_one = collect_chunked(&mut BytesSource(file), tree_id, 1, true)
            .expect("reads")
            .result;
        assert!(!whole.persons.is_empty());
        let (records, kept, counts) = written(&one_by_one);
        let (whole_records, whole_kept, whole_counts) = written(&whole);
        let only: Vec<&String> = records
            .iter()
            .filter(|r| !whole_records.contains(r))
            .collect();
        let only_whole: Vec<&String> = whole_records
            .iter()
            .filter(|r| !records.contains(r))
            .collect();
        assert!(
            only.is_empty() && only_whole.is_empty(),
            "{only:#?}\n{only_whole:#?}"
        );
        assert_eq!(counts, whole_counts);
        assert_eq!(kept, whole_kept);
    }
}

/// What the import keeps, computed a batch of records at a time, is what a
/// comparison of the whole file with the export of the whole result keeps.
#[test]
fn kept_gedcom_computed_in_batches_is_the_whole_files() {
    let fixtures = [
        include_bytes!("../../../tests/fixtures/conformance/maximal551.ged").as_slice(),
        include_bytes!("../../../tests/fixtures/conformance/full551.ged").as_slice(),
        include_bytes!("../../../tests/fixtures/conformance/full70.ged").as_slice(),
        include_bytes!("../../../tests/fixtures/conformance/extensions70.ged").as_slice(),
    ];
    // Each file, and what an export of its import writes: an OxidGene file,
    // whose extensions the import reads, and whose kept GEDCOM the export
    // put back.
    let mut files: Vec<Vec<u8>> = Vec::new();
    for file in fixtures {
        let result = collect(&mut BytesSource(file), Uuid::now_v7()).expect("reads");
        let version = Dataset::from_bytes(file.to_vec()).version();
        let submitter = crate::ImportedSubmitter::default();
        let options =
            crate::keeping::comparison_options(version, &submitter).expect("an export profile");
        let exported = crate::export::export_gedcom(&result.records(), &options).expect("exports");
        files.push(file.to_vec());
        files.push(exported.gedcom.into_bytes());
    }
    for file in &files {
        let file = file.as_slice();
        for chunk in [1, 7, CHUNK_RECORDS] {
            let mut source = BytesSource(file);
            let mut batched = collect_chunked(&mut source, Uuid::now_v7(), chunk, true)
                .expect("reads")
                .result;
            let kept_in_batches = written(&batched).1;

            // The whole file, as the import read it, compared with the
            // export of the whole result.
            let mut data = Dataset::from_bytes(file.to_vec());
            restore_kept_media(&mut data);
            batched.kept.clear();
            crate::keeping::compute(&data, &mut batched);
            assert!(!batched.kept.is_empty());
            let kept_whole = written(&batched).1;
            let only: Vec<&String> = kept_in_batches
                .iter()
                .filter(|r| !kept_whole.contains(r))
                .collect();
            let only_whole: Vec<&String> = kept_whole
                .iter()
                .filter(|r| !kept_in_batches.contains(r))
                .collect();
            assert!(
                only.is_empty() && only_whole.is_empty(),
                "batches of {chunk}:\n{only:#?}\nwhole:\n{only_whole:#?}"
            );
        }
    }
}

/// Pointers resolve whatever the order of the file: a family before its
/// members, a citation before its source, a source before its repository, a
/// link before its medium, a note before its shared note record, a witness
/// before the person.
#[test]
fn records_point_at_records_the_file_gives_later() {
    let file = "0 HEAD\n1 GEDC\n2 VERS 5.5.1\n1 CHAR UTF-8\n\
        0 @F1@ FAM\n1 HUSB @I1@\n1 CHIL @I2@\n1 MARR\n2 DATE 1900\n\
        0 @I2@ INDI\n1 NAME child_1 /Branch_a/\n1 FAMC @F1@\n2 PEDI adopted\n\
        1 BIRT\n2 SOUR @S1@\n1 OBJE @M1@\n1 NOTE @N1@\n1 ASSO @I1@\n2 RELA Godfather\n\
        0 @I1@ INDI\n1 NAME parent_1 /Branch_a/\n1 SEX M\n1 FAMS @F1@\n\
        0 @S1@ SOUR\n1 TITL Register\n1 REPO @R1@\n\
        0 @R1@ REPO\n1 NAME Archives\n\
        0 @M1@ OBJE\n1 FILE photo.jpg\n\
        0 @N1@ NOTE A shared note\n\
        0 TRLR\n";
    for chunk in [1, CHUNK_RECORDS] {
        let result = collect_chunked(
            &mut BytesSource(file.as_bytes()),
            Uuid::now_v7(),
            chunk,
            true,
        )
        .expect("reads")
        .result;
        assert_eq!(result.persons.len(), 2);
        assert_eq!(result.family_spouses.len(), 1);
        assert_eq!(result.family_children.len(), 1);
        assert_eq!(result.family_children[0].child_type, ChildType::Adopted);
        assert_eq!(result.citations.len(), 1);
        assert_eq!(result.source_repositories.len(), 1);
        assert_eq!(result.media_links.len(), 1);
        assert_eq!(result.event_witnesses.len(), 1);
        let note = result.notes.first().expect("the shared note is read");
        assert_eq!(note.text, "A shared note");
        assert!(note.shared_group.is_some());
        assert!(
            !result.warnings.iter().any(|w| w.contains("not found")),
            "{:?}",
            result.warnings
        );
    }
}

/// Every batch a stream hands its sink names only rows written by it or by
/// a batch before it, as a database holding foreign keys requires.
#[test]
fn every_batch_names_rows_written_before_it() {
    let file = include_bytes!("../../../tests/fixtures/conformance/maximal551.ged");
    let mut written: HashSet<Uuid> = HashSet::new();
    let mut dangling = Vec::new();
    stream_chunked(&mut BytesSource(file), Uuid::now_v7(), 1, &mut |batch| {
        let r = &batch.result;
        written.extend(r.persons.iter().map(|p| p.id));
        written.extend(r.families.iter().map(|f| f.id));
        written.extend(r.sources.iter().map(|s| s.id));
        written.extend(r.repositories.iter().map(|s| s.id));
        written.extend(r.media.iter().map(|m| m.id));
        written.extend(r.places.iter().map(|p| p.id));
        written.extend(r.events.iter().map(|e| e.id));
        let mut named: Vec<Uuid> = Vec::new();
        named.extend(r.person_names.iter().map(|n| n.person_id));
        named.extend(
            r.family_children
                .iter()
                .flat_map(|c| [c.family_id, c.person_id]),
        );
        named.extend(
            r.family_spouses
                .iter()
                .flat_map(|c| [c.family_id, c.person_id]),
        );
        named.extend(r.events.iter().flat_map(|e| {
            [e.person_id, e.family_id, e.related_family_id, e.place_id]
                .into_iter()
                .flatten()
        }));
        named.extend(
            r.event_witnesses
                .iter()
                .flat_map(|w| [w.event_id, w.person_id]),
        );
        named.extend(r.citations.iter().map(|c| c.source_id));
        named.extend(
            r.source_repositories
                .iter()
                .flat_map(|l| [l.source_id, l.repository_id]),
        );
        named.extend(r.media_links.iter().map(|l| l.media_id));
        named.extend(r.media.iter().filter_map(|m| m.parent_media_id));
        named.extend(r.vignettes.iter().map(|v| v.media_id));
        named.extend(r.vignettes.iter().filter_map(|v| v.person_id));
        dangling.extend(named.into_iter().filter(|id| !written.contains(id)));
        Ok(())
    })
    .expect("reads");
    assert!(dangling.is_empty(), "{dangling:?}");
}
