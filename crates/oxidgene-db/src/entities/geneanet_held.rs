//! `geneanet_held` table entity — a deposit or a reference the tree holds on
//! Geneanet (docs/geneanet-sync.md §10.3). It names no local record: it is
//! what tells, once the record's identity went with it, that the user
//! deleted it in OxidGene.

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "geneanet_held")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: Uuid,
    pub tree_id: Uuid,
    pub deposit_id: i64,
    /// The reference's view; `None` for the deposit itself.
    pub view_id: Option<i64>,
    pub reference_id: Option<i64>,
    /// The deposit's title, for the review to name it once deleted.
    #[sea_orm(column_type = "Text", nullable)]
    pub label: Option<String>,
    /// Whether the reference has a box on Geneanet.
    pub boxed: bool,
    /// The user confirmed the deletion of the deposit on Geneanet.
    pub delete_confirmed: bool,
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
