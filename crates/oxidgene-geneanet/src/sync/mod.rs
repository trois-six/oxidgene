//! The pure core of the two-way synchronisation of a desktop tree with the
//! user's own Geneanet tree (docs/geneanet-sync.md).
//!
//! Nothing here performs I/O or reads a database. The service drives a sync
//! with these pieces:
//!
//! - [`request`] builds each call of the saisie API, which the login window
//!   sends ([`crate::script::ipc_saisie`]), and decodes its answer, one of
//!   the messages of [`proto`];
//! - [`history`] reads the two histories' pages
//!   ([`crate::script::ipc_history`]), walks them back to the stored cursors
//!   and groups the new entries into the records to read;
//! - [`canonical`] is the form both sides are compared in; [`remote`]
//!   projects Geneanet's records onto it and [`local`] OxidGene's, through
//!   the shared [`vocabulary`];
//! - [`merge`] compares a record's base, local and remote states and settles
//!   it; [`rename`] finds a renamed person again;
//! - [`outbound`] writes an agreed record back onto the one Geneanet
//!   answered, for the writes of phase 3; [`media`] builds those of the
//!   media API ([`crate::script::ipc_media_at`]).

pub mod canonical;
pub mod history;
pub mod local;
pub mod media;
pub mod merge;
pub mod outbound;
pub mod proto;
pub mod remote;
pub mod rename;
pub mod request;
pub mod vocabulary;
