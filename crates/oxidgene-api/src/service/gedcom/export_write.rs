//! An export written (docs/architecture.md §6.2): a tree read whole as one
//! page, written whole; a tree read by pages, its pages handed to
//! `oxidged`'s streaming writer when the destination streams — read back
//! from their spools twice, for the survey that writer starts with, then
//! for the writer — collected into one dataset otherwise. Blocking work: no
//! page reads the database again.

use std::io::Write as _;
use std::path::PathBuf;
use std::sync::Arc;

use oxidgene_core::OxidGeneError;
use oxidgene_gedcom::export::{ExportPart, GedzipFileWriter, PagedExport};

use super::GedzipArchiveWriter;
use super::export_pages::each_page;
use super::export_plan::ExportPlan;
use super::export_read::Read;

/// Where an export is written.
#[derive(Debug, Clone)]
pub enum ExportOutput {
    /// GEDCOM text held whole: a tree duplicated through it.
    Text,
    /// A `.ged` file.
    Ged { path: PathBuf },
    /// A GEDZIP file, its `gedcom.ged` written through the file `spill`;
    /// its media are to add, then the archive to finish.
    Gedzip { path: PathBuf, spill: PathBuf },
}

/// What an export wrote: its text when held whole, the archive of a GEDZIP
/// with the media it is to pack, its warnings, and what a `.ged` lost for
/// its destination.
pub struct Exported {
    /// Whether the records were written as the pages gave them, rather
    /// than collected into one dataset.
    pub streamed: bool,
    pub text: Option<String>,
    pub archive: Option<GedzipArchiveWriter>,
    /// What a GEDZIP must contain, as (storage key, path inside the
    /// archive).
    pub media_files: Vec<(String, String)>,
    pub warnings: Vec<String>,
    pub report: Option<oxidgene_gedcom::DestinationReport>,
}

/// Write the export `plan` describes to `output`, on the blocking pool.
pub(super) async fn write(
    plan: Arc<ExportPlan>,
    output: ExportOutput,
) -> Result<Exported, OxidGeneError> {
    let streams = plan.read.is_some()
        && !matches!(output, ExportOutput::Text)
        && oxidgene_gedcom::export::streams(&plan.ctx, &plan.options());
    let span = tracing::info_span!("export.serialize", export.streamed = streams);
    let writer_plan = Arc::clone(&plan);
    let mut exported = super::super::blocking::run(span, move || {
        let plan = &*writer_plan;
        match &plan.read {
            Some(read) if streams => write_streamed(plan, read, &output),
            Some(read) => write_pages_whole(plan, read, &output),
            None => write_whole_tree(plan, &output),
        }
    })
    .await??;
    let mut warnings = plan.warnings.clone();
    warnings.append(&mut exported.warnings);
    exported.warnings = warnings;
    Ok(exported)
}

/// An export with nothing written yet.
fn exported(plan: &ExportPlan, streamed: bool) -> Exported {
    Exported {
        streamed,
        text: None,
        archive: None,
        media_files: plan.media_files.clone(),
        warnings: Vec::new(),
        report: None,
    }
}

/// The export of a tree read whole, as one page of every part, written
/// whole.
fn write_whole_tree(plan: &ExportPlan, output: &ExportOutput) -> Result<Exported, OxidGeneError> {
    let export = PagedExport::new(&plan.ctx, plan.options(), &plan.kept);
    let mut pass = export.whole();
    if let Some((rows, kept)) = &plan.whole {
        pass.page(&rows.export_records(), &ExportPart::ALL, kept)?;
    }
    let mut done = exported(plan, false);
    write_dataset(pass.into_whole(), output, &mut done)?;
    Ok(done)
}

/// The export of a tree read by pages for a destination that does not
/// stream: the pages collected into one dataset, written whole.
fn write_pages_whole(
    plan: &ExportPlan,
    read: &Read,
    output: &ExportOutput,
) -> Result<Exported, OxidGeneError> {
    let export = PagedExport::new(&plan.ctx, plan.options(), &plan.kept);
    let mut pass = export.whole();
    each_page(plan, read, |p| {
        Ok(pass.page(&p.rows.export_records(), &[p.part()], &p.kept)?)
    })?;
    let mut done = exported(plan, false);
    write_dataset(pass.into_whole(), output, &mut done)?;
    Ok(done)
}

/// The two passes of a streamed export over the pages: the survey, then
/// the writer, which writes the `.ged` or the GEDZIP's `gedcom.ged` as the
/// pages come.
fn write_streamed(
    plan: &ExportPlan,
    read: &Read,
    output: &ExportOutput,
) -> Result<Exported, OxidGeneError> {
    let (file, archive) = match output {
        ExportOutput::Ged { path } => (path, None),
        ExportOutput::Gedzip { path, spill } => (spill, Some(path)),
        ExportOutput::Text => {
            return Err(OxidGeneError::Internal(
                "a text held whole is not streamed".into(),
            ));
        }
    };
    let export = PagedExport::new(&plan.ctx, plan.options(), &plan.kept);
    let mut survey = export.survey()?;
    each_page(plan, read, |p| {
        Ok(survey.page(&p.rows.export_records(), &[p.part()], &p.kept)?)
    })?;
    let survey = survey.into_survey()?;
    let out = std::io::BufWriter::new(std::fs::File::create(file)?);
    let mut pass = export.stream(survey, out)?;
    each_page(plan, read, |p| {
        Ok(pass.page(&p.rows.export_records(), &[p.part()], &p.kept)?)
    })?;
    let mut streamed = pass.finish()?;
    streamed.out.flush()?;
    let mut done = exported(plan, true);
    done.warnings = streamed.warnings;
    done.report = streamed.report;
    if let Some(path) = archive {
        let mut archive = Box::new(GedzipFileWriter::create(path)?);
        archive.write_gedcom_file(file)?;
        done.archive = Some(archive);
    }
    Ok(done)
}

/// Write `whole`, an export's one dataset, to `output`.
fn write_dataset(
    whole: oxidgene_gedcom::export::Whole,
    output: &ExportOutput,
    done: &mut Exported,
) -> Result<(), OxidGeneError> {
    match output {
        ExportOutput::Text => {
            let (text, report, warnings) = whole.into_text()?;
            done.text = Some(text);
            done.report = report;
            done.warnings = warnings;
        }
        ExportOutput::Ged { path } => {
            let mut out = std::io::BufWriter::new(std::fs::File::create(path)?);
            let (report, warnings) = whole.write_ged(&mut out)?;
            out.flush()?;
            done.report = report;
            done.warnings = warnings;
        }
        ExportOutput::Gedzip { path, spill } => {
            let mut archive = Box::new(GedzipFileWriter::create(path)?);
            done.warnings = whole.write_gedzip(&mut archive, spill)?;
            done.archive = Some(archive);
        }
    }
    Ok(())
}
