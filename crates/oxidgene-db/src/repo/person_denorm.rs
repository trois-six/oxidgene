//! Repository for the `person_denorm` materialized person projection.
//!
//! Each row stores one [`PersonProfile`] as JSON. Writes happen right after a
//! mutation, for the bounded affected set computed by the API's invalidation
//! module; reads serve the person detail page, the person list and every
//! pedigree node.
//!
//! This table (together with `person_search`) is what replaced the
//! `oxidgene-cache` crate: the projection is durable, survives restarts, and
//! is identical on desktop (SQLite) and web (PostgreSQL).

use oxidgene_core::error::{DatabaseErrorKind, OxidGeneError};
use oxidgene_core::projection::{PROJECTION_SCHEMA_VERSION, PersonProfile};
use sea_orm::ExprTrait as _;
use sea_orm::sea_query::OnConflict;
use sea_orm::{
    ColumnTrait, ConnectionTrait, DbBackend, EntityTrait, PaginatorTrait, QueryFilter, QueryOrder,
    QuerySelect, Set, Statement,
};
use uuid::Uuid;

use crate::entities::person_denorm::{ActiveModel, Column, Entity, Model};
use crate::repo::db_err;

/// Maximum rows per INSERT batch (5 bind values per row, well under the
/// SQLite / PostgreSQL parameter limits).
const INSERT_CHUNK: usize = 500;

/// Matches only rows this build wrote, so one written by an older one reads as
/// *absent* rather than as data.
///
/// Every field added to `PersonProfile` carries `#[serde(default)]`, so an old
/// payload deserializes cleanly and comes back looking complete — nothing can
/// tell it apart from a person who genuinely has nothing recorded. Checking the
/// version in SQL instead makes a stale row simply not match: `get` returns
/// `None`, `get_many` omits it, `is_materialized` counts it against the tree,
/// and the callers that already rebuild a projection they could not find
/// rebuild these too. No second code path, and no way to forget one.
fn is_current() -> sea_orm::sea_query::SimpleExpr {
    Column::SchemaVersion.eq(PROJECTION_SCHEMA_VERSION)
}

/// Repository for the denormalized person projection table.
pub struct PersonDenormRepo;

impl PersonDenormRepo {
    /// Read one person's projection, if it has been materialized.
    pub async fn get(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
        person_id: Uuid,
    ) -> Result<Option<PersonProfile>, OxidGeneError> {
        let model = Entity::find_by_id(person_id)
            .filter(Column::TreeId.eq(tree_id))
            .filter(is_current())
            .one(db)
            .await
            .map_err(db_err)?;
        model.map(decode).transpose()
    }

    /// Read the projections for a bounded set of persons.
    ///
    /// Missing rows are simply absent from the result — callers rebuild them.
    pub async fn get_many(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
        person_ids: &[Uuid],
    ) -> Result<Vec<PersonProfile>, OxidGeneError> {
        if person_ids.is_empty() {
            return Ok(vec![]);
        }
        let mut out = Vec::with_capacity(person_ids.len());
        for chunk in person_ids.chunks(INSERT_CHUNK) {
            let models = Entity::find()
                .filter(Column::TreeId.eq(tree_id))
                .filter(Column::PersonId.is_in(chunk.iter().copied()))
                .filter(is_current())
                .all(db)
                .await
                .map_err(db_err)?;
            for model in models {
                out.push(decode(model)?);
            }
        }
        Ok(out)
    }

    /// Read every projection of a tree.
    ///
    /// Deliberately *not* filtered by version, unlike [`Self::get`] and
    /// [`Self::get_many`]: this returns a whole tree's worth of people, and
    /// silently dropping the stale ones would answer "who is in this tree" with
    /// a short list. Its one caller checks [`Self::is_materialized`] first and
    /// rebuilds the tree when it answers no, so by the time this runs
    /// there is nothing stale left to filter.
    ///
    /// The rows come back still encoded: decoding a large tree's payloads is
    /// tens of milliseconds of CPU, which the caller runs off its async
    /// workers ([`EncodedProfiles::decode`]).
    pub async fn list_tree(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
    ) -> Result<EncodedProfiles, OxidGeneError> {
        let models = Entity::find()
            .filter(Column::TreeId.eq(tree_id))
            .all(db)
            .await
            .map_err(db_err)?;
        Ok(EncodedProfiles(models))
    }

    /// The rows of a tree's projections that follow person `after` — from
    /// the first when `None` —, at most `limit`, in person order, still
    /// encoded: one range of the `(tree_id, person_id)` index, what a
    /// tree-wide computation reads a page at a time when the tree is too
    /// large to read whole.
    ///
    /// Like [`Self::list_tree`] it is not filtered by version: its caller
    /// materializes the tree first, so nothing stale is left.
    pub async fn rows_after(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
        after: Option<Uuid>,
        limit: u64,
    ) -> Result<EncodedProfiles, OxidGeneError> {
        let mut query = Entity::find().filter(Column::TreeId.eq(tree_id));
        if let Some(after) = after {
            query = query.filter(Column::PersonId.gt(after));
        }
        let models = query
            .order_by_asc(Column::PersonId)
            .limit(limit)
            .all(db)
            .await
            .map_err(db_err)?;
        Ok(EncodedProfiles(models))
    }

    /// The bytes of a tree's stored payloads, which [`Self::list_tree`]
    /// would read: what the memory of its decoded projections is estimated
    /// from before they are read. The lengths come from the values'
    /// headers, so neither backend reads the payloads themselves.
    pub async fn payload_bytes(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
    ) -> Result<u64, OxidGeneError> {
        let backend = db.get_database_backend();
        let placeholder = match backend {
            DbBackend::Sqlite => "?",
            _ => "$1",
        };
        let row = db
            .query_one_raw(Statement::from_sql_and_values(
                backend,
                format!(
                    "SELECT COALESCE(SUM(octet_length(payload)), 0) AS bytes \
                     FROM person_denorm WHERE tree_id = {placeholder}"
                ),
                [tree_id.into()],
            ))
            .await
            .map_err(db_err)?;
        let bytes = row
            .map(|row| row.try_get::<i64>("", "bytes"))
            .transpose()
            .map_err(db_err)?
            .unwrap_or(0);
        Ok(u64::try_from(bytes).unwrap_or(0))
    }

    /// One page of a tree's projections, by person id, less the persons of
    /// `hidden`, which the count leaves out too.
    ///
    /// Like [`Self::list_tree`] it is not filtered by version: its caller
    /// materializes the tree first, so nothing stale is left.
    pub async fn list_page(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
        params: &crate::repo::PaginationParams,
        unseen: crate::repo::Unseen,
    ) -> Result<oxidgene_core::types::Connection<PersonProfile>, OxidGeneError> {
        let page = crate::repo::pagination::paginate(
            db,
            Entity::find()
                .filter(Column::TreeId.eq(tree_id))
                .filter(unseen.condition(Column::PersonId)),
            Column::PersonId,
            params,
            |model: Model| (model.person_id, model),
        )
        .await?;
        let mut decoded = Vec::with_capacity(page.edges.len());
        for edge in page.edges {
            decoded.push(oxidgene_core::types::Edge {
                cursor: edge.cursor,
                node: decode(edge.node)?,
            });
        }
        Ok(oxidgene_core::types::Connection {
            edges: decoded,
            page_info: page.page_info,
            total_count: page.total_count,
        })
    }

    /// Insert or replace the projections for a bounded set of persons.
    pub async fn upsert(
        db: &impl ConnectionTrait,
        entries: &[PersonProfile],
    ) -> Result<(), OxidGeneError> {
        if entries.is_empty() {
            return Ok(());
        }
        for chunk in entries.chunks(INSERT_CHUNK) {
            let models: Vec<ActiveModel> = chunk
                .iter()
                .map(encode)
                .collect::<Result<Vec<_>, OxidGeneError>>()?;
            Entity::insert_many(models)
                .on_conflict(
                    OnConflict::column(Column::PersonId)
                        // `SchemaVersion` belongs in this list: overwriting a
                        // stale row's payload while leaving its old version
                        // behind would rebuild it forever, once per read.
                        .update_columns([
                            Column::TreeId,
                            Column::Payload,
                            Column::SchemaVersion,
                            Column::UpdatedAt,
                        ])
                        .to_owned(),
                )
                .exec(db)
                .await
                .map_err(db_err)?;
        }
        Ok(())
    }

    /// Drop every projection of a tree.
    pub async fn delete_tree(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
    ) -> Result<(), OxidGeneError> {
        Entity::delete_many()
            .filter(Column::TreeId.eq(tree_id))
            .exec(db)
            .await
            .map_err(db_err)?;
        Ok(())
    }

    /// Whether a tree's projections are all usable: it has at least one row,
    /// and none of them was written by an older build.
    ///
    /// This is what "has the tree been materialized" means. It answers no for
    /// a tree nobody has built and for one an older build wrote, *even after
    /// some of its persons were rebuilt one at a time* — opening a person page
    /// heals that person only, and a check satisfied by any current row then
    /// left the rest of the tree stale for good. Callers rebuild on no, so a
    /// schema bump heals the whole tree on its first tree-wide read.
    ///
    /// Every tree read asks this, so both lookups stop at their first row
    /// (the `(tree_id, schema_version)` index serves them) instead of
    /// counting the tree. The stale lookup asks for a version below or above
    /// the current one rather than one unequal to it: an index can seek a
    /// range, but answers `<>` only by reading every row of the tree
    /// (15 ms a pedigree on a tree of 10,000 persons).
    pub async fn is_materialized(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
    ) -> Result<bool, OxidGeneError> {
        let any_row = |current: bool| {
            let version = if current {
                is_current()
            } else {
                Column::SchemaVersion
                    .lt(PROJECTION_SCHEMA_VERSION)
                    .or(Column::SchemaVersion.gt(PROJECTION_SCHEMA_VERSION))
            };
            Entity::find()
                .select_only()
                .column(Column::PersonId)
                .filter(Column::TreeId.eq(tree_id))
                .filter(version)
                .into_tuple::<Uuid>()
                .one(db)
        };
        let stale = any_row(false).await.map_err(db_err)?;
        if stale.is_some() {
            return Ok(false);
        }
        let current = any_row(true).await.map_err(db_err)?;
        Ok(current.is_some())
    }

    /// Take tree `tree_id`'s projections for a whole-tree rebuild on `txn`:
    /// whether the tree still exists.
    ///
    /// On PostgreSQL its `projection_state` row stays locked until `txn`
    /// ends, so two rebuilds of one tree, in this process or in two, run one
    /// after the other and the second finds what the first committed. It is
    /// the row the rebuild's first write locks anyway, through the
    /// generation trigger, taken here before anything is read. On SQLite
    /// the single writer does.
    pub async fn lock_tree(
        txn: &impl ConnectionTrait,
        tree_id: Uuid,
    ) -> Result<bool, OxidGeneError> {
        let backend = txn.get_database_backend();
        let sql = match backend {
            DbBackend::Sqlite => "SELECT generation FROM projection_state WHERE tree_id = ?",
            _ => "SELECT generation FROM projection_state WHERE tree_id = $1 FOR UPDATE",
        };
        txn.query_one_raw(Statement::from_sql_and_values(
            backend,
            sql,
            [tree_id.into()],
        ))
        .await
        .map(|row| row.is_some())
        .map_err(db_err)
    }

    /// The trees holding a projection another build wrote: those the first
    /// tree-wide read would rebuild (see [`Self::is_materialized`]).
    ///
    /// Two index range probes per tree, below and above the current
    /// version, as [`Self::is_materialized`] makes them.
    pub async fn stale_trees(db: &impl ConnectionTrait) -> Result<Vec<Uuid>, OxidGeneError> {
        let backend = db.get_database_backend();
        let (below, above) = match backend {
            DbBackend::Sqlite => ("?", "?"),
            _ => ("$1", "$2"),
        };
        let sql = format!(
            "SELECT t.id AS id FROM tree t \
             WHERE EXISTS (SELECT 1 FROM person_denorm d \
                 WHERE d.tree_id = t.id AND d.schema_version < {below}) \
             OR EXISTS (SELECT 1 FROM person_denorm d \
                 WHERE d.tree_id = t.id AND d.schema_version > {above})"
        );
        let rows = db
            .query_all_raw(Statement::from_sql_and_values(
                backend,
                sql,
                [
                    PROJECTION_SCHEMA_VERSION.into(),
                    PROJECTION_SCHEMA_VERSION.into(),
                ],
            ))
            .await
            .map_err(db_err)?;
        rows.iter()
            .map(|row| row.try_get::<Uuid>("", "id"))
            .collect::<Result<_, _>>()
            .map_err(db_err)
    }

    /// The generation of a tree's projections: a number triggers move in the
    /// transaction of every write to the tree's rows, whatever process makes
    /// it, so that a reader holding projections read at some generation
    /// knows they are still what the table holds while it has not moved.
    /// `None` for a tree that does not exist (any more).
    ///
    /// One primary-key read.
    pub async fn generation(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
    ) -> Result<Option<i64>, OxidGeneError> {
        let backend = db.get_database_backend();
        let placeholder = match backend {
            DbBackend::Sqlite => "?",
            _ => "$1",
        };
        let row = db
            .query_one_raw(Statement::from_sql_and_values(
                backend,
                format!("SELECT generation FROM projection_state WHERE tree_id = {placeholder}"),
                [tree_id.into()],
            ))
            .await
            .map_err(db_err)?;
        row.map(|row| row.try_get::<i64>("", "generation"))
            .transpose()
            .map_err(db_err)
    }

    /// The rows of a tree written since its projections were at generation
    /// `since`: each row carries the generation of its last write, which
    /// triggers set past every generation committed before it. Read in the
    /// transaction that read the tree's generation, they are exactly the
    /// rows that differ from the tree as it was at `since`, the rows
    /// deleted since aside ([`Self::person_ids`] tells those).
    pub async fn changed_since(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
        since: i64,
    ) -> Result<EncodedProfiles, OxidGeneError> {
        let models = Entity::find()
            .filter(Column::TreeId.eq(tree_id))
            .filter(Column::Generation.gt(since))
            .all(db)
            .await
            .map_err(db_err)?;
        Ok(EncodedProfiles(models))
    }

    /// How many rows [`Self::changed_since`] would read: an index range
    /// count.
    pub async fn count_changed_since(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
        since: i64,
    ) -> Result<u64, OxidGeneError> {
        Entity::find()
            .filter(Column::TreeId.eq(tree_id))
            .filter(Column::Generation.gt(since))
            .count(db)
            .await
            .map_err(db_err)
    }

    /// The persons a tree has a projection row for, read from the index.
    pub async fn person_ids(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
    ) -> Result<Vec<Uuid>, OxidGeneError> {
        Entity::find()
            .select_only()
            .column(Column::PersonId)
            .filter(Column::TreeId.eq(tree_id))
            .into_tuple()
            .all(db)
            .await
            .map_err(db_err)
    }

    /// Count every projection row of a tree, current or stale.
    ///
    /// Only for reporting on what is physically stored; use
    /// [`Self::is_materialized`] to decide whether a tree needs building.
    pub async fn count_tree(
        db: &impl ConnectionTrait,
        tree_id: Uuid,
    ) -> Result<u64, OxidGeneError> {
        Entity::find()
            .filter(Column::TreeId.eq(tree_id))
            .count(db)
            .await
            .map_err(db_err)
    }
}

/// The fields of a [`PersonProfile`] its row holds as columns, which the
/// payload therefore leaves out: `person_id` and `tree_id` are the row's own,
/// and `built_at` is its `updated_at`. [`decode`] puts them back.
const ROW_FIELDS: [&str; 3] = ["person_id", "tree_id", "built_at"];

/// Serialize a projection into its storage row.
fn encode(person: &PersonProfile) -> Result<ActiveModel, OxidGeneError> {
    let encode_err = |e: serde_json::Error| {
        OxidGeneError::database(
            DatabaseErrorKind::ProjectionDecode,
            format!("person_denorm encode: {e}"),
        )
    };
    let mut fields = match serde_json::to_value(person).map_err(encode_err)? {
        serde_json::Value::Object(fields) => fields,
        _ => {
            return Err(OxidGeneError::database(
                DatabaseErrorKind::ProjectionDecode,
                "person_denorm encode: not an object",
            ));
        }
    };
    for field in ROW_FIELDS {
        fields.remove(field);
    }
    let payload = serde_json::to_string(&fields).map_err(encode_err)?;
    Ok(ActiveModel {
        person_id: Set(person.person_id),
        tree_id: Set(person.tree_id),
        payload: Set(payload),
        // Stamped from the constant, never from the row being replaced: this
        // payload was just built by *this* binary, whatever wrote the last one.
        schema_version: Set(PROJECTION_SCHEMA_VERSION),
        updated_at: Set(person.built_at.into()),
        // The projection triggers stamp it.
        generation: sea_orm::ActiveValue::NotSet,
    })
}

/// A tree's projection rows as stored, not yet deserialized.
#[derive(Debug)]
pub struct EncodedProfiles(Vec<Model>);

impl EncodedProfiles {
    /// How many projections the rows hold.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether there are no rows at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The bytes of the rows' payloads, from which the memory their decoded
    /// projections take is estimated.
    #[must_use]
    pub fn payload_bytes(&self) -> usize {
        self.0.iter().map(|model| model.payload.len()).sum()
    }

    /// Whether every row was written by this build: a row of another
    /// version cannot be decoded as a current projection.
    #[must_use]
    pub fn is_current(&self) -> bool {
        self.0
            .iter()
            .all(|model| model.schema_version == PROJECTION_SCHEMA_VERSION)
    }

    /// The persons the rows are the projections of.
    pub fn person_ids(&self) -> impl Iterator<Item = Uuid> {
        self.0.iter().map(|model| model.person_id)
    }

    /// Deserialize every row, each with the bytes of its payload: CPU-bound,
    /// so best run on a blocking thread for more than a few rows.
    pub fn decode(self) -> Result<Vec<(PersonProfile, usize)>, OxidGeneError> {
        self.0
            .into_iter()
            .map(|model| {
                let bytes = model.payload.len();
                decode(model).map(|person| (person, bytes))
            })
            .collect()
    }
}

/// Deserialize a storage row back into a projection, with the fields its
/// columns hold ([`ROW_FIELDS`]).
fn decode(model: Model) -> Result<PersonProfile, OxidGeneError> {
    let mut person: PersonProfile = serde_json::from_str(&model.payload).map_err(|e| {
        OxidGeneError::database(
            DatabaseErrorKind::ProjectionDecode,
            format!("person_denorm decode for person {}: {e}", model.person_id),
        )
    })?;
    person.person_id = model.person_id;
    person.tree_id = model.tree_id;
    person.built_at = model.updated_at.with_timezone(&chrono::Utc);
    Ok(person)
}
