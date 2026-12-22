//! `oxidgene-desktop mcp`: the trees served to an MCP client over stdio.
//!
//! Headless, and deliberately smaller than the application: no HTTP listener,
//! no WebView, no background job worker, no purge worker and no job recovery —
//! the desktop window, which may be open on the same database at the same
//! time, owns all of those. Requeuing jobs here would restart an import that
//! window is still running. See `docs/mcp.md` §4.
//!
//! The session is read-only unless the command line carries
//! `--allow-writes` (`docs/mcp.md` §7.1).

use std::path::Path;

use oxidgene_api::mcp::Access;
use oxidgene_db::repo::{MigrationError, SchemaState, connect, schema_state};

/// Serve MCP until the client closes standard input. Returns the exit status.
///
/// Failures are reported on standard error with a generic message: no path,
/// no ID, nothing from the tree.
pub fn run(db_path: &Path, access: Access) -> i32 {
    // An assistant must never be the thing that creates an empty database:
    // that is the application's first launch, not a side effect of a client
    // configured on a machine where it has never run.
    if !db_path.is_file() {
        eprintln!("oxidgene-desktop mcp: no OxidGene database; open the application once first");
        return 1;
    }
    let database_url = format!("sqlite://{}?mode=rw", db_path.display());

    let runtime = match tokio::runtime::Runtime::new() {
        Ok(runtime) => runtime,
        Err(_) => {
            eprintln!("oxidgene-desktop mcp: failed to start the async runtime");
            return 1;
        }
    };
    runtime.block_on(async {
        let Ok(db) = connect(&database_url).await else {
            eprintln!("oxidgene-desktop mcp: failed to open the database");
            return 1;
        };
        // Only the application migrates the file, after copying it.
        match schema_state(&db).await {
            Ok(SchemaState::Existing { pending: false }) => {}
            Ok(_) => {
                eprintln!(
                    "oxidgene-desktop mcp: the database is not up to date with this version \
                     of OxidGene; open the application once first"
                );
                return 1;
            }
            Err(MigrationError::SchemaMismatch) => {
                eprintln!(
                    "oxidgene-desktop mcp: the database was created by another version of \
                     OxidGene; open the application, which says what to do"
                );
                return 1;
            }
            Err(MigrationError::Database(_)) => {
                eprintln!("oxidgene-desktop mcp: failed to read the database");
                return 1;
            }
        }
        match oxidgene_api::mcp::serve_stdio(db, access).await {
            Ok(()) => 0,
            Err(_) => {
                eprintln!("oxidgene-desktop mcp: the session ended with an error");
                1
            }
        }
    })
}
