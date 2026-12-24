//! `geneanet_link` table entity — a tree linked to the user's Geneanet tree
//! (docs/geneanet-sync.md §4).

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "geneanet_link")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub tree_id: Uuid,
    /// The GeneWeb base name.
    pub base: String,
    /// The date of the newest edit-history entry the last sync read, as
    /// Geneanet writes it, without a time zone.
    pub editing_cursor_at: Option<DateTime>,
    /// How many entries of that date the last sync read.
    pub editing_cursor_count: i32,
    /// The same two for the media history.
    pub media_cursor_at: Option<DateTime>,
    pub media_cursor_count: i32,
    /// The newest `audit_entry` of the tree the last sync covered, by id
    /// alone.
    pub local_cursor: Option<Uuid>,
    pub synced_at: Option<DateTimeUtc>,
    pub record_writes: bool,
    pub place_format: Option<String>,
    /// When OxidGene handed the user the file that replaces the Geneanet
    /// tree, until the link after the replacement; `None` otherwise.
    pub replaced_at: Option<DateTimeUtc>,
    /// Whether a sync imports the persons media name outside the tree.
    pub outside_tree: bool,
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
