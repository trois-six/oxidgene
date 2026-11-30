//! An export written from pages of rows ([`PagedExport`]): each page's
//! records built as a dataset of their own, against the
//! [`ExportContext`] of the whole export, and handed to `oxidged`'s
//! streaming writer, or collected into one dataset for the destinations
//! that need it whole.
//!
//! `oxidged` writes record by record exactly what its in-memory writer
//! writes of the whole dataset once a survey has seen every record first
//! (`StreamSurvey`): the pages are built twice, for the survey, then for the
//! writer ([`PagedExport::survey`], [`PagedExport::stream`]). Its export
//! profiles stream when their folds read nothing but the record they fold;
//! for the others (Geneanet, Ancestry…), and for a GEDZIP that keeps media as
//! extension records, which only a rewrite of the whole dataset expresses,
//! the pages are collected into one dataset ([`PagedExport::whole`]).

use std::io::Write;

use oxidged::model::{Dataset, RecordRef};
use oxidged::profile::{ExportOptions as ProfileOptions, ExportStream, Exporter};
use oxidged::tree::Structure;
use oxidged::{Bom, GedcomStreamWriter, GedcomVersion, GedcomWriter, StreamSurvey};
use oxidgene_core::types::GedcomKept;

use super::context::ExportContext;
use super::{
    BuildState, ExportError, ExportOptions, ExportPart, ExportRecords, ExportTarget, build_parts,
    destination_report, front,
};
use crate::DestinationReport;
use crate::keeping::{self, KeptGedcom, KeptXrefs};

/// The rank of a record's type in the order a dataset's records are
/// written: what `Dataset::records` yields.
fn rank(record: &RecordRef<'_>) -> usize {
    match record {
        RecordRef::Header(_) => 0,
        RecordRef::Submitter(_) => 1,
        RecordRef::Submission(_) => 2,
        RecordRef::Individual(_) => 3,
        RecordRef::Family(_) => 4,
        RecordRef::Note(_) => 5,
        RecordRef::Source(_) => 6,
        RecordRef::Repository(_) => 7,
        RecordRef::Multimedia(_) => 8,
        // An untyped record, or a type `oxidged` adds: written last, as
        // the extension records are.
        _ => 9,
    }
}

/// The writer of the `gedcom.ged` of a GEDZIP: GEDCOM 7.0, after a
/// byte-order mark.
fn gedzip_writer() -> GedcomWriter {
    GedcomWriter::new()
        .gedcom_version(GedcomVersion::V7_0)
        .bom(Bom::Always)
}

/// The exporter of a `.ged` for the destination of `options`: the
/// credentials left out, as `oxidged` does by default.
fn exporter(options: &ExportOptions<'_>) -> Exporter {
    Exporter::new(options.choices.destination).options(ProfileOptions::default())
}

/// An export of pages of rows: see the module's documentation.
pub struct PagedExport<'c> {
    ctx: &'c ExportContext,
    options: ExportOptions<'c>,
    /// The header the pages are built under.
    built_front: Dataset,
    /// The header the writer starts with: the built one, read again from its
    /// text when kept GEDCOM is put back, as every page is.
    front: Dataset,
    kept: Option<Kept<'c>>,
}

/// What the import kept, put back beneath the records an export writes.
struct Kept<'c> {
    xrefs: KeptXrefs<'c>,
    /// The records kept whole, as written (`@K…@`): placed after the
    /// records of their type.
    records: Dataset,
    structures: Vec<Structure>,
    /// The kept structures left out before any page: the scan's, and those
    /// of the records kept whole.
    left_out: usize,
}

impl<'c> PagedExport<'c> {
    /// An export with `options` of the records `ctx` numbers, putting back
    /// what `kept` scanned.
    #[must_use]
    pub fn new(ctx: &'c ExportContext, options: ExportOptions<'c>, kept: &'c KeptGedcom) -> Self {
        let built_front = front(ctx, &options);
        if kept.is_empty() {
            return Self {
                ctx,
                options,
                front: built_front.clone(),
                built_front,
                kept: None,
            };
        }
        let xrefs = kept.xrefs(ctx, options.choices);
        let (structures, records_left_out) = keeping::kept_records(kept, options.choices, &xrefs);
        let (front, _) =
            keeping::read_again(&built_front, &[], options.choices, &xrefs, Vec::new());
        let (records, _) = keeping::read_again(
            &built_front,
            &[],
            options.choices,
            &xrefs,
            structures.clone(),
        );
        Self {
            ctx,
            options,
            built_front,
            front,
            kept: Some(Kept {
                xrefs,
                records,
                structures,
                left_out: kept.left_out() + records_left_out,
            }),
        }
    }

    /// The first pass of a streamed export: the survey of every record,
    /// given the pages in the order they are written.
    ///
    /// # Errors
    ///
    /// [`ExportError::Write`] when the destination does not stream.
    pub fn survey(&self) -> Result<Pass<'_, 'c, std::io::Sink>, ExportError> {
        let survey = match self.options.target {
            ExportTarget::Gedzip { .. } => StreamSurvey::new(gedzip_writer().config(), &self.front),
            ExportTarget::Gedcom => exporter(&self.options)
                .survey(&self.front)
                .ok_or_else(|| not_streamed(&self.options))?,
        };
        Ok(self.pass(Sink::Survey(survey)))
    }

    /// The second pass of a streamed export: the records written into
    /// `out` as the pages give them again, `survey` the first pass's.
    ///
    /// # Errors
    ///
    /// [`ExportError::Write`] when writing the header fails.
    pub fn stream<W: Write>(
        &self,
        survey: StreamSurvey,
        out: W,
    ) -> Result<Pass<'_, 'c, W>, ExportError> {
        let sink = match self.options.target {
            ExportTarget::Gedzip { .. } => Sink::Plain(
                GedcomStreamWriter::surveyed(out, &self.front, survey)
                    .map_err(ExportError::Write)?,
            ),
            ExportTarget::Gedcom => Sink::Profile(
                exporter(&self.options)
                    .stream(out, &self.front, survey)
                    .map_err(ExportError::Write)?,
            ),
        };
        Ok(self.pass(sink))
    }

    /// The pages collected into one dataset, for a destination that does
    /// not stream.
    #[must_use]
    pub fn whole(&self) -> Pass<'_, 'c, std::io::Sink> {
        self.pass(Sink::Whole {
            data: self.built_front.clone(),
            rows: Vec::new(),
        })
    }

    fn pass<W: Write>(&self, sink: Sink<W>) -> Pass<'_, 'c, W> {
        Pass {
            export: self,
            sink,
            state: BuildState::default(),
            rank: 0,
            left_out: 0,
        }
    }
}

/// Whether an export of the records `ctx` numbers with `options` streams:
/// whether its destination writes a record reading that record alone, and
/// nothing is kept as an extension record of the whole dataset. Its records
/// are built as GEDCOM 5.5.1.
#[must_use]
pub fn streams(ctx: &ExportContext, options: &ExportOptions<'_>) -> bool {
    match options.target {
        ExportTarget::Gedzip { .. } => !ctx.keeps_media_as_extensions(),
        ExportTarget::Gedcom => exporter(options).streams(GedcomVersion::V5_5_1),
    }
}

/// The error of a destination asked to stream that does not.
fn not_streamed(options: &ExportOptions<'_>) -> ExportError {
    ExportError::Write(oxidged::WriteError::Io(std::io::Error::other(format!(
        "the `{}` export does not stream",
        options.choices.destination.id()
    ))))
}

/// Where a pass sends the records of its pages.
enum Sink<W: Write> {
    Survey(StreamSurvey),
    /// A `.ged`, written by the destination's export profile.
    Profile(ExportStream<W>),
    /// The `gedcom.ged` of a GEDZIP.
    Plain(GedcomStreamWriter<W>),
    /// One dataset, and the kept rows of its records, put back at its end.
    Whole {
        data: Dataset,
        rows: Vec<GedcomKept>,
    },
}

/// One pass over the pages of an export ([`PagedExport`]).
pub struct Pass<'p, 'c, W: Write> {
    export: &'p PagedExport<'c>,
    sink: Sink<W>,
    state: BuildState,
    /// The rank of the type of the records written last ([`rank`]): the
    /// records kept whole of the types before it are written.
    rank: usize,
    /// The kept structures the pages left out.
    left_out: usize,
}

/// A finished pass of a streamed export: the output, its warnings, and
/// what a `.ged` lost for its destination.
pub struct Streamed<W> {
    pub out: W,
    pub warnings: Vec<String>,
    pub report: Option<DestinationReport>,
}

/// The dataset of a whole export ([`PagedExport::whole`]), to be written by
/// [`Whole::write_ged`], [`Whole::write_gedzip`] or [`Whole::into_text`].
pub struct Whole {
    data: Dataset,
    kept_media: std::collections::HashSet<String>,
    target_gedzip: bool,
    destination: &'static super::ExportProfile,
    pub warnings: Vec<String>,
}

impl<W: Write> Pass<'_, '_, W> {
    /// Build the records `parts` names of the rows of `records`, a page, and
    /// send them on; `kept` holds the kept rows of its records.
    ///
    /// # Errors
    ///
    /// [`ExportError::Write`] when the writer fails.
    pub fn page(
        &mut self,
        records: &ExportRecords<'_>,
        parts: &[ExportPart<'_>],
        kept: &[GedcomKept],
    ) -> Result<(), ExportError> {
        let export = self.export;
        if let Sink::Whole { data, rows } = &mut self.sink {
            build_parts(
                data,
                export.ctx,
                records,
                &export.options,
                parts,
                &mut self.state,
            );
            rows.extend(kept.iter().cloned());
            return Ok(());
        }
        let mut page = export.built_front.clone();
        build_parts(
            &mut page,
            export.ctx,
            records,
            &export.options,
            parts,
            &mut self.state,
        );
        if let Some(put) = &export.kept {
            let (read, left_out) =
                keeping::read_again(&page, kept, export.options.choices, &put.xrefs, Vec::new());
            page = read;
            self.left_out += left_out;
        }
        for record in page.records().skip(1) {
            self.catch_up(rank(&record))?;
            self.send(record)?;
        }
        Ok(())
    }

    /// Send the records kept whole of the types ranked before `next`.
    fn catch_up(&mut self, next: usize) -> Result<(), ExportError> {
        if next <= self.rank {
            return Ok(());
        }
        let export = self.export;
        if let Some(kept) = &export.kept {
            for record in kept.records.records().skip(1) {
                let ranked = rank(&record);
                if ranked >= self.rank && ranked < next {
                    self.send(record)?;
                }
            }
        }
        self.rank = next;
        Ok(())
    }

    fn send(&mut self, record: RecordRef<'_>) -> Result<(), ExportError> {
        match &mut self.sink {
            Sink::Survey(survey) => survey.add(record),
            Sink::Profile(stream) => stream.write_record(record).map_err(ExportError::Write)?,
            Sink::Plain(writer) => writer.write_record(record).map_err(ExportError::Write)?,
            Sink::Whole { .. } => unreachable!("a whole pass sends no record"),
        }
        Ok(())
    }

    /// The warnings of the pass: its pages', and the kept structures left
    /// out, counted once.
    fn warnings(&mut self, page_left_out: usize) -> Vec<String> {
        let mut warnings = std::mem::take(&mut self.state.warnings);
        let left_out = page_left_out + self.export.kept.as_ref().map_or(0, |kept| kept.left_out);
        if left_out > 0 {
            warnings.push(format!(
                "{left_out} kept GEDCOM structures had no place left in the tree and were left out"
            ));
        }
        warnings
    }
}

impl Pass<'_, '_, std::io::Sink> {
    /// The survey a first pass made.
    ///
    /// # Errors
    ///
    /// [`ExportError::Write`] when this is not a survey.
    pub fn into_survey(mut self) -> Result<StreamSurvey, ExportError> {
        self.catch_up(usize::MAX)?;
        match self.sink {
            Sink::Survey(survey) => Ok(survey),
            _ => Err(not_streamed(&self.export.options)),
        }
    }

    /// The dataset a whole pass collected, what the import kept put back.
    ///
    /// # Panics
    ///
    /// When this is not a whole pass.
    #[must_use]
    pub fn into_whole(mut self) -> Whole {
        let export = self.export;
        let Sink::Whole { data, rows } = std::mem::replace(
            &mut self.sink,
            Sink::Whole {
                data: Dataset::default(),
                rows: Vec::new(),
            },
        ) else {
            unreachable!("a pass collecting no dataset")
        };
        let (data, left_out) = match &export.kept {
            None => (data, 0),
            Some(kept) => keeping::read_again(
                &data,
                &rows,
                export.options.choices,
                &kept.xrefs,
                kept.structures.clone(),
            ),
        };
        let warnings = self.warnings(left_out);
        Whole {
            data,
            kept_media: export.ctx.kept_media_xrefs(),
            target_gedzip: matches!(export.options.target, ExportTarget::Gedzip { .. }),
            destination: export.options.choices.destination,
            warnings,
        }
    }
}

impl<W: Write> Pass<'_, '_, W> {
    /// The end of a streamed export's second pass: the trailer written.
    ///
    /// # Errors
    ///
    /// [`ExportError::Write`] when the writer fails, or the pages did not
    /// give the records the survey saw.
    pub fn finish(mut self) -> Result<Streamed<W>, ExportError> {
        self.catch_up(usize::MAX)?;
        let left_out = self.left_out;
        let warnings = self.warnings(left_out);
        let destination = self.export.options.choices.destination;
        match self.sink {
            Sink::Profile(stream) => {
                let (out, report) = stream.finish().map_err(ExportError::Write)?;
                Ok(Streamed {
                    out,
                    warnings,
                    report: Some(destination_report(destination, &report)),
                })
            }
            Sink::Plain(writer) => {
                let (out, _) = writer.finish().map_err(ExportError::Write)?;
                Ok(Streamed {
                    out,
                    warnings,
                    report: None,
                })
            }
            Sink::Survey(_) | Sink::Whole { .. } => Err(not_streamed(&self.export.options)),
        }
    }
}

impl Whole {
    /// The export as text: a `.ged` as its destination writes it, the
    /// `gedcom.ged` of a GEDZIP otherwise.
    ///
    /// # Errors
    ///
    /// [`ExportError::Write`] when the writer fails.
    pub fn into_text(
        self,
    ) -> Result<(String, Option<DestinationReport>, Vec<String>), ExportError> {
        let target = if self.target_gedzip {
            WholeTarget::Gedzip
        } else {
            WholeTarget::Gedcom
        };
        let (text, report) =
            super::write_gedcom(&self.data, target, self.destination, &self.kept_media)?;
        Ok((text, report, self.warnings))
    }

    /// Write the `.ged` into `out`, as its destination writes it.
    ///
    /// # Errors
    ///
    /// [`ExportError::Write`] if the writer or `out` fails.
    pub fn write_ged(
        self,
        out: &mut dyn Write,
    ) -> Result<(Option<DestinationReport>, Vec<String>), ExportError> {
        let report = super::write_ged_to(&self.data, self.destination, out)?;
        Ok((Some(report), self.warnings))
    }

    /// Write the `gedcom.ged` into `archive`, through the file `spill` when
    /// media are kept as extension records.
    ///
    /// # Errors
    ///
    /// [`ExportError::Write`] if the GEDCOM writer fails, [`ExportError::Gedzip`]
    /// or [`ExportError::Io`] if the archive or `spill` cannot be written.
    pub fn write_gedzip<A: Write + std::io::Seek>(
        self,
        archive: &mut super::GedzipFileWriter<A>,
        spill: &std::path::Path,
    ) -> Result<Vec<String>, ExportError> {
        super::write_gedzip_gedcom(self.data, &self.kept_media, archive, spill)?;
        Ok(self.warnings)
    }
}

/// What a whole dataset is written as.
#[derive(Debug, Clone, Copy)]
pub(super) enum WholeTarget {
    Gedcom,
    Gedzip,
}
