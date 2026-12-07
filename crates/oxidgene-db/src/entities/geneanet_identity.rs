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
