//! REST handler for the GEDCOM export destinations.
//!
//! A genealogy file is imported and exported only as a job (see
//! [`super::file_import`] and [`super::file_export`]).

use axum::Json;

use oxidgene_service::service::gedcom;

/// GET /api/v1/gedcom/export-destinations
///
/// The programs a plain GEDCOM can be written for, as GraphQL's
/// `exportDestinations` lists them: the standard versions first, then the
/// programs by name.
pub async fn export_destinations() -> Json<Vec<gedcom::ExportDestination>> {
    Json(gedcom::export_destinations())
}
