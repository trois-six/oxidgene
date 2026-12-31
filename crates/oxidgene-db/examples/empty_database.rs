//! Create the empty SQLite database the application creates at its first
//! launch, for a check of the packaged desktop that opens no window
//! (`scripts/desktop-smoke.py`):
//!
//! ```text
//! cargo run -p oxidgene-db --example empty_database -- <file>
//! ```
//!
//! The file must not exist yet.

use std::error::Error;
use std::path::PathBuf;

use oxidgene_db::repo::{connect, run_migrations};

fn main() -> Result<(), Box<dyn Error>> {
    let file = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .ok_or("usage: empty_database <file>")?;
    // Reserved first, so that a database already there is never migrated.
    std::fs::File::create_new(&file)?;
    let url = format!("sqlite://{}?mode=rw", file.display());
    tokio::runtime::Runtime::new()?.block_on(async {
        let db = connect(&url).await?;
        run_migrations(&db).await?;
        db.close().await?;
        Ok(())
    })
}
