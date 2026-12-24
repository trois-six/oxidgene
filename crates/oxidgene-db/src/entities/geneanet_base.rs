//! `geneanet_base` table entity — a remote person or family as both sides
//! agreed on it at the end of the last sync, the base of the three-way
//! merge (docs/geneanet-sync.md §4).

use sea_orm::entity::prelude::*;

use super::sea_enums::GeneanetBaseKind;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "geneanet_base")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: Uuid,
    pub tree_id: Uuid,
    pub kind: GeneanetBaseKind,
    /// The local person or family, by id alone: the row outlives its
    /// deletion.
    pub entity_id: Uuid,
    pub remote_key: Option<String>,
    pub remote_index: Option<i64>,
    /// The record in the canonical form, as JSON.
    #[sea_orm(column_type = "Text")]
    pub record: String,
    /// The version of the canonical form `record` is written in.
    pub format_version: i32,
    /// The Geneanet `digest` read with the record.
    pub digest: Option<String>,
    /// OxidGene's state differs from `record` and waits to be sent to
    /// Geneanet.
    pub waiting: bool,
    /// Geneanet's state read since `record` was agreed and not yet reviewed,
    /// in the same canonical form: the export's record at a link whose base
    /// an import recorded before it.
    #[sea_orm(column_type = "Text", nullable)]
    pub remote_record: Option<String>,
    /// Why Geneanet refused OxidGene's last write of the record, or what
    /// keeps it from being written (docs/geneanet-sync.md §9.1).
    #[sea_orm(column_type = "Text", nullable)]
    pub refusal: Option<String>,
    /// The user chose to send OxidGene's change.
    pub chosen: bool,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {
    #[sea_orm(
        belongs_to = "super::tree::Entity",
        from = "Column::TreeId",
        to = "super::tree::Column::Id"
    )]
    Tree,
}

impl Related<super::tree::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::Tree.def()
    }
}

impl ActiveModelBehavior for ActiveModel {}
