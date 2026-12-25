//! `geneanet_identity` table entity — what names a record of the tree on
//! Geneanet (docs/geneanet-sync.md §4).
//!
//! Exactly one of the five record columns is set on every row; the
//! database enforces it with a `CHECK`.

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "geneanet_identity")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: Uuid,
    pub tree_id: Uuid,
    pub person_id: Option<Uuid>,
    pub family_id: Option<Uuid>,
    /// A document or one of its pages.
    pub media_id: Option<Uuid>,
    pub media_link_id: Option<Uuid>,
    pub vignette_id: Option<Uuid>,
    /// A person's GeneWeb key, `surname|first name|occurrence` as Geneanet
    /// folds it.
    pub remote_key: Option<String>,
    /// The person's or family's index in the GeneWeb base.
    pub remote_index: Option<i64>,
    pub deposit_id: Option<i64>,
    pub view_id: Option<i64>,
    pub reference_id: Option<i64>,
    /// A person or family the reader left out of the synchronisation.
    pub local_only: bool,
    /// A link's or a box's base: the key of the person its reference
    /// names, as the last sync agreed on it.
    pub reference_person: Option<String>,
    /// A box's base: Geneanet's rectangle, as JSON `[x1, y1, x2, y2]`.
    pub reference_box: Option<String>,
    /// A page's base: the hash of its transcript's text.
    pub transcript_hash: Option<String>,
    /// What keeps a record OxidGene created from being created on Geneanet
    /// (docs/geneanet-sync.md §9.1).
    #[sea_orm(column_type = "Text", nullable)]
    pub refusal: Option<String>,
    /// The user chose to create the record on Geneanet, or to send the
    /// medium or its changes.
    pub chosen: bool,
    /// A person's: up to when their entries of Geneanet's edit history are
    /// known (docs/geneanet-sync.md §6.2.2).
    pub read_until: Option<DateTime>,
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
