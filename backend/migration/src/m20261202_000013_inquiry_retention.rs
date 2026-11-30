//! A contact request keeps the farmer's name, phone and message for
//! `INQUIRY_KEEP_DAYS` only: then the daily task clears them and keeps the
//! row (its status, dates, the lead it counted, the review written from it).
//! So the name and phone may now be NULL, but only together: a request has
//! its whole contact or none. The checks on a set value (not blank, a
//! Vietnamese mobile) still hold, since a CHECK passes on NULL.

use sea_orm_migration::prelude::*;

use crate::schema::{add_check, drop_constraint, run, Inquiries};

#[derive(DeriveMigrationName)]
pub struct Migration;

const CONTACT_TOGETHER: &str = "chk_inquiries_contact_together";

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .alter_table(
                Table::alter()
                    .table(Inquiries::Table)
                    .modify_column(ColumnDef::new(Inquiries::RequesterName).null())
                    .modify_column(ColumnDef::new(Inquiries::RequesterPhone).null())
                    .to_owned(),
            )
            .await?;
        run(
            manager,
            &[add_check(
                &Inquiries::Table,
                CONTACT_TOGETHER,
                Expr::col(Inquiries::RequesterName)
                    .is_null()
                    .eq(Expr::col(Inquiries::RequesterPhone).is_null()),
            )],
        )
        .await
    }

    /// Refused while a cleared request exists: its contact cannot come back.
    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        run(
            manager,
            &[drop_constraint(&Inquiries::Table, CONTACT_TOGETHER)],
        )
        .await?;
        manager
            .alter_table(
                Table::alter()
                    .table(Inquiries::Table)
                    .modify_column(ColumnDef::new(Inquiries::RequesterName).not_null())
                    .modify_column(ColumnDef::new(Inquiries::RequesterPhone).not_null())
                    .to_owned(),
            )
            .await
    }
}
