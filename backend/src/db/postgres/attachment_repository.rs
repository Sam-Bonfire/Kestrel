use crate::core::error::KestrelError;
use crate::core::models::Attachment;
use sqlx::PgPool;
use std::sync::Arc;
use uuid::Uuid;

pub struct PostgresAttachmentRepository {
    pool: Arc<PgPool>,
}

impl PostgresAttachmentRepository {
    pub fn new(pool: Arc<PgPool>) -> Self {
        Self { pool }
    }

    pub async fn get_attachments_for_message(
        &self,
        message_id: Uuid,
    ) -> Result<Vec<Attachment>, KestrelError> {
        let attachments =
            sqlx::query_as::<_, Attachment>("SELECT * FROM attachments WHERE message_id = $1")
                .bind(message_id)
                .fetch_all(&*self.pool)
                .await
                .map_err(KestrelError::Database)?;

        Ok(attachments)
    }
}
