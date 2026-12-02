//! GraphQL pages of the audit log and the record versions. Their entries
//! are core's records, which derive their GraphQL objects themselves
//! (docs/api.md, Contract types).

use oxidgene_core::history::{AuditEntry, RecordVersion, VersionChange};

connection!(
    GqlAuditEntryEdge,
    GqlAuditEntryConnection,
    AuditEntry,
    AuditEntry
);
connection!(
    GqlRecordVersionEdge,
    GqlRecordVersionConnection,
    RecordVersion,
    RecordVersion
);
connection!(
    GqlVersionChangeEdge,
    GqlVersionChangeConnection,
    VersionChange,
    VersionChange
);
