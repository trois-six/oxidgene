//! What the reader chose to send to Geneanet, and whether a sync handles the
//! persons outside the Geneanet tree (docs/geneanet-sync.md §4).
//!
//! `chosen` says that the user asked for a record, or a medium, to be sent.
//! What waited before this column existed was never chosen by name, and waits
//! for the next review; a medium already chosen for upload (an identity
//! without a deposit) keeps its choice.

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

const ADDED: [(&str, &str); 3] = [
    ("geneanet_base", "chosen"),
    ("geneanet_identity", "chosen"),
    ("geneanet_link", "outside_tree"),
];

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for (table, column) in ADDED {
            manager
                .alter_table(
                    Table::alter()
                        .table(Alias::new(table))
                        .add_column(
                            ColumnDef::new(Alias::new(column))
                                .boolean()
                                .not_null()
                                .default(false),
                        )
                        .to_owned(),
                )
                .await?;
        }
        manager
            .exec_stmt(
                Query::update()
                    .table(Alias::new("geneanet_identity"))
                    .value(Alias::new("chosen"), true)
                    .and_where(Expr::col(Alias::new("media_id")).is_not_null())
                    .and_where(Expr::col(Alias::new("deposit_id")).is_null())
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for (table, column) in ADDED {
            manager
                .alter_table(
                    Table::alter()
                        .table(Alias::new(table))
                        .drop_column(Alias::new(column))
                        .to_owned(),
                )
                .await?;
        }
        Ok(())
    }
}
