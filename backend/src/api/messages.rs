use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::auth::AuthUser;
use super::router::AppState;
use crate::core::error::KestrelError;
use crate::core::repository::{AccountRepository, FilterRepository, MessageRepository};
use crate::db::pool::DbPool;
use crate::db::postgres::message_repository::PostgresMessageRepository;
use crate::db::sqlite::message_repository::SqliteMessageRepository;

// --- Request / Response types ---

#[derive(Deserialize, specta::Type)]
pub struct MessageListParams {
    pub account_id: Option<Uuid>,
    pub folder: Option<String>,
    pub cursor: Option<String>,
    #[serde(default = "default_limit")]
    #[specta(type = f64)]
    pub limit: i64,
}

fn default_limit() -> i64 {
    50
}

#[derive(Serialize, specta::Type)]
pub struct MessageListResponse {
    pub messages: Vec<MessageSummary>,
    pub next_cursor: Option<String>,
    #[specta(type = f64)]
    pub total: usize,
}

#[derive(Serialize, specta::Type)]
pub struct MessageSummary {
    pub id: Uuid,
    pub account_id: Uuid,
    pub external_id: String,
    pub thread_id: String,
    pub subject: Option<String>,
    pub sender_name: Option<String>,
    pub sender_email: String,
    pub snippet: Option<String>,
    #[specta(type = f64)]
    pub date_received: i64,
    pub is_read: bool,
    pub is_archived: bool,
    pub has_attachments: bool,
    pub is_set_aside: bool,
    pub labels: Option<String>,
    pub has_conflict: bool,
}

#[derive(Serialize, specta::Type)]
pub struct MessageDetail {
    pub id: Uuid,
    pub account_id: Uuid,
    pub external_id: String,
    pub thread_id: String,
    pub subject: Option<String>,
    pub sender_name: Option<String>,
    pub sender_email: String,
    pub recipients: String,
    #[specta(type = f64)]
    pub date_sent: i64,
    #[specta(type = f64)]
    pub date_received: i64,
    pub snippet: Option<String>,
    pub body_text: Option<String>,
    pub body_html: Option<String>,
    pub labels: Option<String>,
    pub is_read: bool,
    pub is_archived: bool,
    pub is_deleted: bool,
    pub has_attachments: bool,
    pub is_set_aside: bool,
    pub has_conflict: bool,
    pub conflict: Option<super::revisions::ConflictInfo>,
    #[specta(type = f64)]
    pub created_at: i64,
    #[specta(type = f64)]
    pub updated_at: i64,
}

#[derive(Deserialize, specta::Type)]
pub struct StarParams {
    pub is_starred: bool,
}

#[derive(Deserialize, specta::Type)]
pub struct LabelParams {
    pub labels: Vec<String>,
}

#[derive(Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum BulkActionType {
    MarkRead,
    Archive,
    Trash,
    ToggleStar,
    ApplyLabel,
    RemoveLabel,
}

#[derive(Deserialize, specta::Type)]
pub struct BulkActionParams {
    pub message_ids: Vec<Uuid>,
    pub action: BulkActionType,
    // Provide an action_value, e.g. boolean for mark_read
    pub action_value: Option<bool>,
    pub label: Option<String>,
}

// --- K-039: GET /api/v1/messages ---

pub async fn list_messages(
    State(state): State<AppState>,
    AuthUser { user_id }: AuthUser,
    Query(params): Query<MessageListParams>,
) -> Result<Json<MessageListResponse>, KestrelError> {
    let limit = params.limit.clamp(1, 50);
    let folder = params.folder.as_deref();
    let cursor = params.cursor.as_deref();

    let messages =
        list_messages_from_db(&state, user_id, params.account_id, folder, cursor, limit).await?;

    let next_cursor = if messages.len() == limit as usize {
        messages.last().map(|m| m.date_received.to_string())
    } else {
        None
    };

    let total = messages.len();

    let summaries: Vec<MessageSummary> = messages
        .into_iter()
        .map(|m| MessageSummary {
            id: m.id.0,
            account_id: m.account_id.0,
            external_id: m.external_id,
            thread_id: m.thread_id,
            subject: m.subject,
            sender_name: m.sender_name,
            sender_email: m.sender_email,
            snippet: m.snippet,
            date_received: m.date_received,
            is_read: m.is_read,
            is_archived: m.is_archived,
            has_attachments: m.has_attachments,
            is_set_aside: m.is_set_aside,
            labels: m.labels,
            has_conflict: m.has_conflict,
        })
        .collect();

    Ok(Json(MessageListResponse {
        messages: summaries,
        next_cursor,
        total,
    }))
}

async fn list_messages_from_db(
    state: &AppState,
    user_id: Uuid,
    account_id: Option<Uuid>,
    folder: Option<&str>,
    cursor: Option<&str>,
    limit: i64,
) -> Result<Vec<crate::core::models::Message>, KestrelError> {
    // If account_id is provided, verify it belongs to the user
    let account_id = match account_id {
        Some(aid) => {
            // Verify ownership
            let owns = verify_account_ownership(state, user_id, aid).await?;
            if !owns {
                return Err(KestrelError::NotFound("Account not found".to_string()));
            }
            Some(aid)
        }
        None => {
            // No account filter — list from all user accounts
            // For simplicity, we pass None and let the repo handle it
            None
        }
    };

    match &state.db {
        DbPool::Sqlite(pool) => {
            let repo = SqliteMessageRepository::new(pool.clone());
            Ok(repo
                .list(user_id, account_id, folder, cursor, limit)
                .await?)
        }
        DbPool::Postgres(pool) => {
            let repo = PostgresMessageRepository::new(pool.clone());
            Ok(repo
                .list(user_id, account_id, folder, cursor, limit)
                .await?)
        }
    }
}

// --- K-040: GET /api/v1/messages/:id ---

pub async fn get_message(
    State(state): State<AppState>,
    AuthUser { user_id }: AuthUser,
    Path(message_id): Path<Uuid>,
) -> Result<Json<MessageDetail>, KestrelError> {
    let mut msg = find_message_from_db(&state, message_id)
        .await?
        .ok_or_else(|| KestrelError::NotFound("Message not found".to_string()))?;

    // Verify the message belongs to an account owned by this user
    let owns = verify_account_ownership(&state, user_id, msg.account_id.0).await?;
    if !owns {
        return Err(KestrelError::NotFound("Message not found".to_string()));
    }

    // On-demand body fetching (Task 2.2)
    if msg.body_text.is_none()
        && msg.body_html.is_none()
        && let Some(account) = find_account_from_db(&state, msg.account_id.0).await?
        && let Some(token) = &account.access_token
    {
        let plugin_manager = state.plugin_manager.read().await;
        if let Some(plugin) = plugin_manager.find_by_id(&account.provider)
            && let Ok(body) = plugin
                .as_mail_provider()
                .fetch_message_body(token, &msg.external_id)
                .await
        {
            msg.body_text = body.body_text;
            msg.body_html = body.body_html;
            // Save back to DB
            match &state.db {
                DbPool::Sqlite(pool) => {
                    let repo = SqliteMessageRepository::new(pool.clone());
                    let _ = repo.upsert(&msg).await;
                }
                DbPool::Postgres(pool) => {
                    let repo = PostgresMessageRepository::new(pool.clone());
                    let _ = repo.upsert(&msg).await;
                }
            }
        }
    }

    Ok(Json(MessageDetail {
        id: msg.id.0,
        account_id: msg.account_id.0,
        external_id: msg.external_id,
        thread_id: msg.thread_id,
        subject: msg.subject,
        sender_name: msg.sender_name,
        sender_email: msg.sender_email,
        recipients: msg.recipients,
        date_sent: msg.date_sent,
        date_received: msg.date_received,
        snippet: msg.snippet,
        body_text: msg.body_text,
        body_html: msg.body_html,
        labels: msg.labels,
        is_read: msg.is_read,
        is_archived: msg.is_archived,
        is_deleted: msg.is_deleted,
        has_attachments: msg.has_attachments,
        is_set_aside: msg.is_set_aside,
        has_conflict: msg.has_conflict,
        conflict: if msg.has_conflict {
            super::revisions::latest_conflict_info(&state, "message", msg.id.0).await?
        } else {
            None
        },
        created_at: msg.created_at,
        updated_at: msg.updated_at,
    }))
}

pub async fn dismiss_message_conflict(
    State(state): State<AppState>,
    AuthUser { user_id }: AuthUser,
    Path(message_id): Path<Uuid>,
) -> Result<Json<MessageDetail>, KestrelError> {
    let mut msg = find_message_from_db(&state, message_id)
        .await?
        .ok_or_else(|| KestrelError::NotFound("Message not found".to_string()))?;

    let owns = verify_account_ownership(&state, user_id, msg.account_id.0).await?;
    if !owns {
        return Err(KestrelError::NotFound("Message not found".to_string()));
    }

    msg.has_conflict = false;
    msg.updated_at = chrono::Utc::now().timestamp();

    match &state.db {
        DbPool::Sqlite(pool) => {
            SqliteMessageRepository::new(pool.clone())
                .upsert(&msg)
                .await?;
        }
        DbPool::Postgres(pool) => {
            PostgresMessageRepository::new(pool.clone())
                .upsert(&msg)
                .await?;
        }
    }

    Ok(Json(MessageDetail {
        id: msg.id.0,
        account_id: msg.account_id.0,
        external_id: msg.external_id,
        thread_id: msg.thread_id,
        subject: msg.subject,
        sender_name: msg.sender_name,
        sender_email: msg.sender_email,
        recipients: msg.recipients,
        date_sent: msg.date_sent,
        date_received: msg.date_received,
        snippet: msg.snippet,
        body_text: msg.body_text,
        body_html: msg.body_html,
        labels: msg.labels,
        is_read: msg.is_read,
        is_archived: msg.is_archived,
        is_deleted: msg.is_deleted,
        has_attachments: msg.has_attachments,
        is_set_aside: msg.is_set_aside,
        has_conflict: msg.has_conflict,
        conflict: None,
        created_at: msg.created_at,
        updated_at: msg.updated_at,
    }))
}

async fn find_message_from_db(
    state: &AppState,
    message_id: Uuid,
) -> Result<Option<crate::core::models::Message>, KestrelError> {
    match &state.db {
        DbPool::Sqlite(pool) => {
            let repo = SqliteMessageRepository::new(pool.clone());
            Ok(repo.find_by_id(message_id).await?)
        }
        DbPool::Postgres(pool) => {
            let repo = PostgresMessageRepository::new(pool.clone());
            Ok(repo.find_by_id(message_id).await?)
        }
    }
}

async fn find_account_from_db(
    state: &AppState,
    account_id: Uuid,
) -> Result<Option<crate::core::models::Account>, KestrelError> {
    use crate::core::repository::AccountRepository;
    use crate::db::postgres::account_repository::PostgresAccountRepository;
    use crate::db::sqlite::account_repository::SqliteAccountRepository;

    match &state.db {
        DbPool::Sqlite(pool) => {
            let repo = SqliteAccountRepository::new(pool.clone(), state.vault_secret.clone())
                .with_fallback_key(state.vault_old_secret.clone());
            Ok(repo.find_by_id(account_id).await?)
        }
        DbPool::Postgres(pool) => {
            let repo = PostgresAccountRepository::new(pool.clone(), state.vault_secret.clone())
                .with_fallback_key(state.vault_old_secret.clone());
            Ok(repo.find_by_id(account_id).await?)
        }
    }
}

// --- K-041: POST /api/v1/messages/:id/read ---

pub async fn mark_read(
    State(state): State<AppState>,
    AuthUser { user_id }: AuthUser,
    Path(message_id): Path<Uuid>,
) -> Result<StatusCode, KestrelError> {
    verify_message_ownership(&state, user_id, message_id).await?;
    set_message_read(&state, message_id, true).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn set_message_read(
    state: &AppState,
    message_id: Uuid,
    is_read: bool,
) -> Result<(), KestrelError> {
    match &state.db {
        DbPool::Sqlite(pool) => {
            let repo = SqliteMessageRepository::new(pool.clone());
            repo.set_read(message_id, is_read).await?;
        }
        DbPool::Postgres(pool) => {
            let repo = PostgresMessageRepository::new(pool.clone());
            repo.set_read(message_id, is_read).await?;
        }
    }
    Ok(())
}

// --- K-042: POST /api/v1/messages/:id/archive ---

pub async fn archive_message(
    State(state): State<AppState>,
    AuthUser { user_id }: AuthUser,
    Path(message_id): Path<Uuid>,
) -> Result<StatusCode, KestrelError> {
    verify_message_ownership(&state, user_id, message_id).await?;
    set_message_archived(&state, message_id, true).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(serde::Deserialize)]
pub struct SnoozeRequest {
    pub snoozed_until: Option<i64>, // Changed from `until: String` based on the front-end code previously sending timestamp directly
}

pub async fn snooze_message(
    State(state): State<AppState>,
    AuthUser { user_id }: AuthUser,
    Path(message_id): Path<Uuid>,
    Json(payload): Json<SnoozeRequest>,
) -> Result<StatusCode, KestrelError> {
    verify_message_ownership(&state, user_id, message_id).await?;
    set_message_snoozed_until(&state, message_id, payload.snoozed_until).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn unsnooze_message(
    State(state): State<AppState>,
    AuthUser { user_id }: AuthUser,
    Path(message_id): Path<Uuid>,
) -> Result<StatusCode, KestrelError> {
    verify_message_ownership(&state, user_id, message_id).await?;
    set_message_snoozed_until(&state, message_id, None).await?;
    Ok(StatusCode::NO_CONTENT)
}

// --- Set Aside: reference-later pile (local flag, no provider sync) ---

#[derive(serde::Deserialize, specta::Type)]
pub struct SetAsideParams {
    pub is_set_aside: bool,
}

pub async fn set_aside_message(
    State(state): State<AppState>,
    AuthUser { user_id }: AuthUser,
    Path(message_id): Path<Uuid>,
    Json(payload): Json<SetAsideParams>,
) -> Result<StatusCode, KestrelError> {
    verify_message_ownership(&state, user_id, message_id).await?;
    match &state.db {
        DbPool::Sqlite(pool) => {
            SqliteMessageRepository::new(pool.clone())
                .set_aside(message_id, payload.is_set_aside)
                .await?;
        }
        DbPool::Postgres(pool) => {
            PostgresMessageRepository::new(pool.clone())
                .set_aside(message_id, payload.is_set_aside)
                .await?;
        }
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn set_message_snoozed_until(
    state: &AppState,
    message_id: Uuid,
    snoozed_until: Option<i64>,
) -> Result<(), KestrelError> {
    match &state.db {
        DbPool::Sqlite(pool) => {
            let repo = SqliteMessageRepository::new(pool.clone());
            repo.set_snoozed_until(message_id, snoozed_until).await?;
        }
        DbPool::Postgres(pool) => {
            let repo = PostgresMessageRepository::new(pool.clone());
            repo.set_snoozed_until(message_id, snoozed_until).await?;
        }
    }
    Ok(())
}

async fn set_message_archived(
    state: &AppState,
    message_id: Uuid,
    is_archived: bool,
) -> Result<(), KestrelError> {
    match &state.db {
        DbPool::Sqlite(pool) => {
            let repo = SqliteMessageRepository::new(pool.clone());
            repo.set_archived(message_id, is_archived).await?;
        }
        DbPool::Postgres(pool) => {
            let repo = PostgresMessageRepository::new(pool.clone());
            repo.set_archived(message_id, is_archived).await?;
        }
    }
    Ok(())
}

// --- K-043: POST /api/v1/messages/:id/trash ---

pub async fn trash_message(
    State(state): State<AppState>,
    AuthUser { user_id }: AuthUser,
    Path(message_id): Path<Uuid>,
) -> Result<StatusCode, KestrelError> {
    verify_message_ownership(&state, user_id, message_id).await?;
    set_message_deleted(&state, message_id, true).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn set_message_deleted(
    state: &AppState,
    message_id: Uuid,
    is_deleted: bool,
) -> Result<(), KestrelError> {
    match &state.db {
        DbPool::Sqlite(pool) => {
            let repo = SqliteMessageRepository::new(pool.clone());
            repo.set_deleted(message_id, is_deleted).await?;
        }
        DbPool::Postgres(pool) => {
            let repo = PostgresMessageRepository::new(pool.clone());
            repo.set_deleted(message_id, is_deleted).await?;
        }
    }
    Ok(())
}

// --- Ownership verification helpers ---

#[must_use = "the returned ownership boolean must be checked"]
async fn verify_account_ownership(
    state: &AppState,
    user_id: Uuid,
    account_id: Uuid,
) -> Result<bool, KestrelError> {
    use crate::core::repository::AccountRepository;
    use crate::db::postgres::account_repository::PostgresAccountRepository;
    use crate::db::sqlite::account_repository::SqliteAccountRepository;

    match &state.db {
        DbPool::Sqlite(pool) => {
            let repo = SqliteAccountRepository::new(pool.clone(), state.vault_secret.clone())
                .with_fallback_key(state.vault_old_secret.clone());
            let account = repo.find_by_id(account_id).await?;
            Ok(account.map(|a| *a.user_id == user_id).unwrap_or(false))
        }
        DbPool::Postgres(pool) => {
            let repo = PostgresAccountRepository::new(pool.clone(), state.vault_secret.clone())
                .with_fallback_key(state.vault_old_secret.clone());
            let account = repo.find_by_id(account_id).await?;
            Ok(account.map(|a| *a.user_id == user_id).unwrap_or(false))
        }
    }
}

async fn verify_message_ownership(
    state: &AppState,
    user_id: Uuid,
    message_id: Uuid,
) -> Result<(), KestrelError> {
    let msg = find_message_from_db(state, message_id).await?;
    let msg = msg.ok_or_else(|| KestrelError::NotFound("Message not found".to_string()))?;
    let owns = verify_account_ownership(state, user_id, msg.account_id.0).await?;
    if !owns {
        return Err(KestrelError::NotFound("Message not found".to_string()));
    }
    Ok(())
}

// --- Toggle Star (via Labels) ---

pub async fn toggle_star(
    State(state): State<AppState>,
    AuthUser { user_id }: AuthUser,
    Path(message_id): Path<Uuid>,
    axum::Json(params): axum::Json<StarParams>,
) -> Result<StatusCode, KestrelError> {
    verify_message_ownership(&state, user_id, message_id).await?;

    let msg = find_message_from_db(&state, message_id).await?.unwrap();
    let mut labels: Vec<String> = msg
        .labels
        .and_then(|l| serde_json::from_str(&l).ok())
        .unwrap_or_default();

    let star_label = "STARRED".to_string();

    if params.is_starred && !labels.contains(&star_label) {
        labels.push(star_label);
    } else if !params.is_starred {
        labels.retain(|l| l != "STARRED");
    }

    let labels_json = serde_json::to_string(&labels).ok();

    match &state.db {
        DbPool::Sqlite(pool) => {
            let repo = SqliteMessageRepository::new(pool.clone());
            repo.set_labels(message_id, labels_json).await?;
        }
        DbPool::Postgres(pool) => {
            let repo = PostgresMessageRepository::new(pool.clone());
            repo.set_labels(message_id, labels_json).await?;
        }
    }

    Ok(StatusCode::NO_CONTENT)
}

// --- Update Labels ---

pub async fn update_labels(
    State(state): State<AppState>,
    AuthUser { user_id }: AuthUser,
    Path(message_id): Path<Uuid>,
    axum::Json(params): axum::Json<LabelParams>,
) -> Result<StatusCode, KestrelError> {
    verify_message_ownership(&state, user_id, message_id).await?;

    let labels_json = serde_json::to_string(&params.labels).ok();

    match &state.db {
        DbPool::Sqlite(pool) => {
            let repo = SqliteMessageRepository::new(pool.clone());
            repo.set_labels(message_id, labels_json).await?;
        }
        DbPool::Postgres(pool) => {
            let repo = PostgresMessageRepository::new(pool.clone());
            repo.set_labels(message_id, labels_json).await?;
        }
    }

    Ok(StatusCode::NO_CONTENT)
}

// --- Bulk Action ---

pub async fn bulk_action(
    State(state): State<AppState>,
    AuthUser { user_id }: AuthUser,
    axum::Json(params): axum::Json<BulkActionParams>,
) -> Result<StatusCode, KestrelError> {
    for msg_id in &params.message_ids {
        if verify_message_ownership(&state, user_id, *msg_id)
            .await
            .is_err()
        {
            continue; // Skip messages they don't own
        }

        match params.action {
            BulkActionType::MarkRead => {
                let val = params.action_value.unwrap_or(true);
                set_message_read(&state, *msg_id, val).await?;
            }
            BulkActionType::Archive => {
                let val = params.action_value.unwrap_or(true);
                set_message_archived(&state, *msg_id, val).await?;
            }
            BulkActionType::Trash => {
                let val = params.action_value.unwrap_or(true);
                set_message_deleted(&state, *msg_id, val).await?;
            }
            BulkActionType::ToggleStar => {
                let val = params.action_value.unwrap_or(true);
                if let Some(msg) = find_message_from_db(&state, *msg_id).await? {
                    let mut labels: Vec<String> = msg
                        .labels
                        .and_then(|l| serde_json::from_str(&l).ok())
                        .unwrap_or_default();

                    let star_label = "STARRED".to_string();
                    if val && !labels.contains(&star_label) {
                        labels.push(star_label);
                    } else if !val {
                        labels.retain(|l| l != "STARRED");
                    }

                    let labels_json = serde_json::to_string(&labels).ok();

                    match &state.db {
                        DbPool::Sqlite(pool) => {
                            let repo = SqliteMessageRepository::new(pool.clone());
                            repo.set_labels(*msg_id, labels_json).await?;
                        }
                        DbPool::Postgres(pool) => {
                            let repo = PostgresMessageRepository::new(pool.clone());
                            repo.set_labels(*msg_id, labels_json).await?;
                        }
                    }
                }
            }
            BulkActionType::ApplyLabel => {
                if let Some(label_to_apply) = &params.label {
                    let msg_opt = find_message_from_db(&state, *msg_id).await?;
                    if let Some(msg) = msg_opt {
                        let mut labels: Vec<String> = msg
                            .labels
                            .and_then(|l| serde_json::from_str(&l).ok())
                            .unwrap_or_default();

                        if !labels.contains(label_to_apply) {
                            labels.push(label_to_apply.clone());
                            let labels_json = serde_json::to_string(&labels).ok();
                            match &state.db {
                                DbPool::Sqlite(pool) => {
                                    let repo = SqliteMessageRepository::new(pool.clone());
                                    repo.set_labels(*msg_id, labels_json).await?;
                                }
                                DbPool::Postgres(pool) => {
                                    let repo = PostgresMessageRepository::new(pool.clone());
                                    repo.set_labels(*msg_id, labels_json).await?;
                                }
                            }
                        }
                    }
                }
            }
            BulkActionType::RemoveLabel => {
                if let Some(label_to_remove) = &params.label {
                    let msg_opt = find_message_from_db(&state, *msg_id).await?;
                    if let Some(msg) = msg_opt {
                        let mut labels: Vec<String> = msg
                            .labels
                            .and_then(|l| serde_json::from_str(&l).ok())
                            .unwrap_or_default();

                        if labels.contains(label_to_remove) {
                            labels.retain(|l| l != label_to_remove);
                            let labels_json = serde_json::to_string(&labels).ok();
                            match &state.db {
                                DbPool::Sqlite(pool) => {
                                    let repo = SqliteMessageRepository::new(pool.clone());
                                    repo.set_labels(*msg_id, labels_json).await?;
                                }
                                DbPool::Postgres(pool) => {
                                    let repo = PostgresMessageRepository::new(pool.clone());
                                    repo.set_labels(*msg_id, labels_json).await?;
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    Ok(StatusCode::NO_CONTENT)
}

// --- Download Attachment (Task 3) ---

async fn get_attachments_for_message(
    state: &AppState,
    message_id: Uuid,
) -> Result<Vec<crate::core::models::Attachment>, KestrelError> {
    match &state.db {
        DbPool::Sqlite(pool) => {
            crate::db::sqlite::attachment_repository::AttachmentRepository::new(
                std::sync::Arc::new(pool.clone()),
            )
            .get_attachments_for_message(crate::core::types::DbUuid(message_id))
            .await
        }
        DbPool::Postgres(pool) => {
            crate::db::postgres::attachment_repository::PostgresAttachmentRepository::new(
                std::sync::Arc::new(pool.clone()),
            )
            .get_attachments_for_message(message_id)
            .await
        }
    }
}

fn sanitize_header_filename(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| !matches!(c, '\r' | '\n' | '"' | '\\' | '/' | '\0'))
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "attachment".to_string()
    } else {
        trimmed.to_string()
    }
}

pub async fn download_attachment(
    State(state): State<AppState>,
    AuthUser { user_id }: AuthUser,
    Path((message_id, filename)): Path<(Uuid, String)>,
) -> Result<axum::response::Response, KestrelError> {
    // 1. Verify ownership and fetch message
    let msg = find_message_from_db(&state, message_id)
        .await?
        .ok_or_else(|| KestrelError::NotFound("Message not found".to_string()))?;
    let owns = verify_account_ownership(&state, user_id, msg.account_id.0).await?;
    if !owns {
        return Err(KestrelError::Forbidden(
            "You do not own this account".to_string(),
        ));
    }

    // 2. Fetch the attachment metadata from DB
    let attachments = get_attachments_for_message(&state, message_id).await?;
    let attachment = attachments
        .iter()
        .find(|a| a.filename == filename)
        .ok_or_else(|| KestrelError::NotFound("Attachment not found".into()))?;

    let external_attachment_id = attachment
        .external_id
        .as_ref()
        .ok_or_else(|| KestrelError::BadRequest("Attachment has no external ID".into()))?;

    // 3. Fetch account and tokens
    let account = match &state.db {
        DbPool::Sqlite(pool) => {
            crate::db::sqlite::account_repository::SqliteAccountRepository::new(
                pool.clone(),
                state.vault_secret.clone(),
            )
            .with_fallback_key(state.vault_old_secret.clone())
            .find_by_id(msg.account_id.0)
            .await?
        }
        DbPool::Postgres(pool) => {
            crate::db::postgres::account_repository::PostgresAccountRepository::new(
                pool.clone(),
                state.vault_secret.clone(),
            )
            .with_fallback_key(state.vault_old_secret.clone())
            .find_by_id(msg.account_id.0)
            .await?
        }
    }
    .ok_or_else(|| KestrelError::NotFound("Account not found".into()))?;

    let auth_token = account.access_token.ok_or_else(|| {
        KestrelError::BadRequest("Account is missing an access token".to_string())
    })?;

    // 4. Download via plugin
    let plugin_manager = state.plugin_manager.read().await;
    let plugin = plugin_manager
        .find_by_id(&account.provider)
        .ok_or_else(|| {
            KestrelError::Internal(Box::new(crate::core::error::SimpleError(format!(
                "Plugin {} not loaded",
                account.provider
            ))))
        })?;

    let bytes = plugin
        .as_mail_provider()
        .download_attachment(&auth_token, &msg.external_id, external_attachment_id)
        .await
        .map_err(|e| {
            KestrelError::Internal(Box::new(crate::core::error::SimpleError(format!(
                "Plugin error: {:?}",
                e
            ))))
        })?;

    // 5. Stream to client
    let safe_filename = sanitize_header_filename(&attachment.filename);
    axum::response::Response::builder()
        .status(StatusCode::OK)
        .header(
            axum::http::header::CONTENT_TYPE,
            attachment.content_type.clone(),
        )
        .header(
            axum::http::header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"{}\"", safe_filename),
        )
        .body(axum::body::Body::from(bytes))
        .map_err(|e| KestrelError::Internal(Box::new(e)))
}

// --- Redirect Attachment (Task K-122) ---

pub async fn redirect_attachment(
    State(state): State<AppState>,
    AuthUser { user_id }: AuthUser,
    Path((message_id, filename)): Path<(Uuid, String)>,
) -> Result<axum::response::Response, KestrelError> {
    // 1. Fetch message from DB
    let msg = find_message_from_db(&state, message_id)
        .await?
        .ok_or_else(|| KestrelError::NotFound("Message not found".to_string()))?;

    // 2. Verify account ownership (return 403 Forbidden if not owned)
    let owns = verify_account_ownership(&state, user_id, msg.account_id.0).await?;
    if !owns {
        return Err(KestrelError::Forbidden(
            "You do not own this account".to_string(),
        ));
    }

    // 3. Fetch attachment metadata from DB
    let attachments = get_attachments_for_message(&state, message_id).await?;

    let attachment = attachments
        .iter()
        .find(|a| a.filename == filename)
        .ok_or_else(|| KestrelError::NotFound("Attachment not found".into()))?;

    let external_attachment_id = attachment
        .external_id
        .as_ref()
        .ok_or_else(|| KestrelError::BadRequest("Attachment has no external ID".into()))?;

    // 4. Fetch account details
    let account = find_account_from_db(&state, msg.account_id.0)
        .await?
        .ok_or_else(|| KestrelError::NotFound("Account not found".into()))?;

    let auth_token = account.access_token.ok_or_else(|| {
        KestrelError::BadRequest("Account is missing an access token".to_string())
    })?;

    // 5. Query plugin for CDN URL
    let plugin_manager = state.plugin_manager.read().await;
    let plugin = plugin_manager
        .find_by_id(&account.provider)
        .ok_or_else(|| {
            KestrelError::Internal(Box::new(crate::core::error::SimpleError(format!(
                "Plugin {} not loaded",
                account.provider
            ))))
        })?;

    let cdn_url = plugin
        .as_mail_provider()
        .get_attachment_url(&auth_token, &msg.external_id, external_attachment_id)
        .await
        .map_err(|e| {
            KestrelError::Internal(Box::new(crate::core::error::SimpleError(format!(
                "Plugin error: {:?}",
                e
            ))))
        })?;

    // 6. Return 302 Redirect with Location header
    Ok(axum::response::Response::builder()
        .status(StatusCode::FOUND)
        .header(axum::http::header::LOCATION, cdn_url)
        .body(axum::body::Body::empty())
        .unwrap())
}

// --- Outbound Send Logic (Task 37) ---

#[derive(serde::Deserialize, serde::Serialize, specta::Type)]
pub struct SendAttachmentPayload {
    pub filename: String,
    pub content_type: String,
    pub base64_content: String,
}

#[derive(serde::Deserialize, serde::Serialize, specta::Type)]
pub struct SendMessageRequest {
    pub account_id: Uuid,
    pub to: Vec<String>,
    pub cc: Option<Vec<String>>,
    pub bcc: Option<Vec<String>>,
    pub subject: String,
    pub body_html: Option<String>,
    pub body_text: Option<String>,
    pub attachments: Option<Vec<SendAttachmentPayload>>,
}

#[derive(Serialize, specta::Type)]
pub struct SendMessageResponse {
    pub id: String,
    pub queued: bool,
}

/// Heuristic transport-failure detector for opaque plugin errors (K-880).
/// Auth and validation failures must keep failing loudly; only network-like
/// errors are intercepted into the offline queue.
fn is_network_error(message: &str) -> bool {
    const NETWORK_MARKERS: &[&str] = &[
        "timeout",
        "timed out",
        "connection",
        "network",
        "dns",
        "unreachable",
        "reset by peer",
        "broken pipe",
        "econn",
        "etimedout",
        "enotfound",
        "eai_again",
        "econnrefused",
        "econnreset",
        "offline",
        "failed to connect",
        "tls",
        "certificate",
        "socket",
    ];
    let lower = message.to_lowercase();
    NETWORK_MARKERS.iter().any(|m| lower.contains(m))
}

/// Persist a failed send into the offline queue for replay (K-880).
/// Returns the queue resource id used as the queued response id.
async fn enqueue_offline_send(
    db: &DbPool,
    payload: &SendMessageRequest,
) -> Result<String, sqlx::Error> {
    let resource_id = uuid::Uuid::new_v4().to_string();
    let payload_json = serde_json::to_string(payload).unwrap_or_default();
    match db {
        DbPool::Sqlite(pool) => {
            sqlx::query(
                "INSERT INTO offline_queue (action, resource_type, resource_id, payload, retry_count) \
                 VALUES ('send-message', 'message', ?, ?, 0)",
            )
            .bind(&resource_id)
            .bind(&payload_json)
            .execute(pool)
            .await?;
        }
        DbPool::Postgres(pool) => {
            sqlx::query(
                "INSERT INTO offline_queue (action, resource_type, resource_id, payload, retry_count) \
                 VALUES ('send-message', 'message', $1, $2, 0)",
            )
            .bind(&resource_id)
            .bind(&payload_json)
            .execute(pool)
            .await?;
        }
    }
    Ok(resource_id)
}

pub async fn send_message(
    State(state): State<AppState>,
    AuthUser { user_id }: AuthUser,
    axum::Json(payload): axum::Json<SendMessageRequest>,
) -> Result<Json<SendMessageResponse>, KestrelError> {
    // 1. Fetch account and verify ownership
    let account = match &state.db {
        DbPool::Sqlite(pool) => {
            crate::db::sqlite::account_repository::SqliteAccountRepository::new(
                pool.clone(),
                state.vault_secret.clone(),
            )
            .with_fallback_key(state.vault_old_secret.clone())
            .find_by_id(payload.account_id)
            .await?
        }
        DbPool::Postgres(pool) => {
            crate::db::postgres::account_repository::PostgresAccountRepository::new(
                pool.clone(),
                state.vault_secret.clone(),
            )
            .with_fallback_key(state.vault_old_secret.clone())
            .find_by_id(payload.account_id)
            .await?
        }
    };

    let account = account.ok_or_else(|| KestrelError::NotFound("Account not found".to_string()))?;
    if *account.user_id != user_id {
        return Err(KestrelError::NotFound("Account not found".to_string()));
    }

    let auth_token = account.access_token.ok_or_else(|| {
        KestrelError::BadRequest("Account is missing an access token".to_string())
    })?;

    // 2. Map request payload to plugin WIT payload
    use base64::{Engine as _, engine::general_purpose::STANDARD as b64};
    let mapped_attachments = match payload.attachments.as_ref() {
        Some(atts) => {
            let mut mapped = Vec::new();
            for a in atts {
                // Remove data uri prefix if present
                let b64_str = if a.base64_content.contains(",") {
                    a.base64_content
                        .split(",")
                        .nth(1)
                        .unwrap_or(&a.base64_content)
                } else {
                    &a.base64_content
                };
                let bytes = b64.decode(b64_str).map_err(|e| {
                    KestrelError::BadRequest(format!("Invalid base64 attachment: {}", e))
                })?;
                mapped.push(crate::plugins::traits::AttachmentPayload {
                    filename: a.filename.clone(),
                    content_type: a.content_type.clone(),
                    content: bytes,
                });
            }
            Some(mapped)
        }
        None => None,
    };

    let wit_payload = crate::plugins::traits::SendMessagePayload {
        to: payload.to.clone(),
        cc: payload.cc.clone(),
        bcc: payload.bcc.clone(),
        subject: payload.subject.clone(),
        body_html: payload.body_html.clone().unwrap_or_default(),
        attachments: mapped_attachments,
    };

    // 3. Dispatch to plugin manager
    let plugin_manager = state.plugin_manager.read().await;
    let plugin = plugin_manager
        .find_by_id(&account.provider)
        .ok_or_else(|| {
            KestrelError::Internal(Box::new(crate::core::error::SimpleError(format!(
                "Plugin {} not loaded",
                account.provider
            ))))
        })?;

    if let Err(e) = plugin
        .as_mail_provider()
        .send_message(&auth_token, wit_payload)
        .await
    {
        // Network-aware interceptor (K-880): transport failures are queued
        // for replay instead of surfacing a 502 to the client.
        if is_network_error(&e.to_string()) {
            let queue_id =
                enqueue_offline_send(&state.db, &payload)
                    .await
                    .map_err(|enqueue_err| {
                        KestrelError::BadGateway(format!(
                            "Dispatch failed ({e}) and queueing failed: {enqueue_err}"
                        ))
                    })?;
            return Ok(Json(SendMessageResponse {
                id: queue_id,
                queued: true,
            }));
        }
        return Err(KestrelError::BadGateway(format!(
            "Dispatch failed: {:?}",
            e
        )));
    }

    // 4. Insert message immediately into local DB
    let id = uuid::Uuid::new_v4();
    let has_attachments = payload.attachments.is_some();
    let now = chrono::Utc::now().timestamp();

    let msg = crate::core::models::Message {
        id: crate::core::types::DbUuid(id),
        account_id: crate::core::types::DbUuid(account.id.0),
        external_id: format!("local-sent-{}", id),
        thread_id: format!("thread-{}", id),
        subject: Some(payload.subject.clone()),
        sender_name: None,
        sender_email: account.display_name.clone(),
        recipients: payload.to.join(", "),
        date_sent: now,
        date_received: now,
        snippet: Some("Sent message...".to_string()),
        body_text: payload.body_text.clone(),
        body_html: payload.body_html.clone(),
        labels: Some("[\"SENT\"]".to_string()),
        is_read: true,
        is_archived: false,
        is_deleted: false,
        has_attachments,
        snoozed_until: None,
        is_set_aside: false,
        has_conflict: false,
        created_at: now,
        updated_at: now,
    };

    match &state.db {
        DbPool::Sqlite(pool) => {
            let repo = SqliteMessageRepository::new(pool.clone());
            repo.upsert(&msg).await?;
        }
        DbPool::Postgres(pool) => {
            let repo = PostgresMessageRepository::new(pool.clone());
            repo.upsert(&msg).await?;
        }
    }

    // 5. Return success response (UI expects SendMessageResponse)
    Ok(Json(SendMessageResponse {
        id: format!("local-sent-{}", id),
        queued: false,
    }))
}

pub async fn mute_thread(
    State(state): State<AppState>,
    AuthUser { user_id }: AuthUser,
    Path(message_id): Path<Uuid>,
) -> Result<StatusCode, KestrelError> {
    let msg = find_message_from_db(&state, message_id)
        .await?
        .ok_or_else(|| KestrelError::NotFound("Message not found".to_string()))?;

    let owns = verify_account_ownership(&state, user_id, msg.account_id.0).await?;
    if !owns {
        return Err(KestrelError::NotFound("Message not found".to_string()));
    }

    match &state.db {
        DbPool::Sqlite(pool) => {
            let repo = SqliteMessageRepository::new(pool.clone());
            repo.set_thread_muted(&msg.thread_id).await?;
        }
        DbPool::Postgres(pool) => {
            let repo = PostgresMessageRepository::new(pool.clone());
            repo.set_thread_muted(&msg.thread_id).await?;
        }
    }
    Ok(StatusCode::NO_CONTENT)
}

pub async fn report_phishing(
    State(state): State<AppState>,
    AuthUser { user_id }: AuthUser,
    Path(message_id): Path<Uuid>,
) -> Result<StatusCode, KestrelError> {
    verify_message_ownership(&state, user_id, message_id).await?;
    match &state.db {
        DbPool::Sqlite(pool) => {
            let repo = SqliteMessageRepository::new(pool.clone());
            repo.report_phishing(message_id).await?;
        }
        DbPool::Postgres(pool) => {
            let repo = PostgresMessageRepository::new(pool.clone());
            repo.report_phishing(message_id).await?;
        }
    }
    Ok(StatusCode::NO_CONTENT)
}

pub async fn get_raw_eml(
    State(state): State<AppState>,
    AuthUser { user_id }: AuthUser,
    Path(message_id): Path<Uuid>,
) -> Result<axum::response::Response, KestrelError> {
    let msg = find_message_from_db(&state, message_id)
        .await?
        .ok_or_else(|| KestrelError::NotFound("Message not found".to_string()))?;

    let owns = verify_account_ownership(&state, user_id, msg.account_id.0).await?;
    if !owns {
        return Err(KestrelError::NotFound("Message not found".to_string()));
    }

    // 1. Fetch attachments
    let attachments = get_attachments_for_message(&state, message_id).await?;

    // 2. Fetch full body and plugin info if needed
    let mut body_text = msg.body_text.clone();
    let mut body_html = msg.body_html.clone();

    // 3. Fetch account and plugins if attachments exist or body is missing
    let mut downloaded_attachments = Vec::new();
    if !attachments.is_empty() || body_text.is_none() && body_html.is_none() {
        let account = find_account_from_db(&state, msg.account_id.0)
            .await?
            .ok_or_else(|| KestrelError::NotFound("Account not found".into()))?;

        let auth_token = account.access_token.ok_or_else(|| {
            KestrelError::BadRequest("Account is missing an access token".to_string())
        })?;

        let plugin_manager = state.plugin_manager.read().await;
        let plugin = plugin_manager
            .find_by_id(&account.provider)
            .ok_or_else(|| {
                KestrelError::Internal(Box::new(crate::core::error::SimpleError(format!(
                    "Plugin {} not loaded",
                    account.provider
                ))))
            })?;

        let provider = plugin.as_mail_provider();

        // fetch bodies if needed
        if body_text.is_none()
            && body_html.is_none()
            && let Ok(body) = provider
                .fetch_message_body(&auth_token, &msg.external_id)
                .await
        {
            body_text = body.body_text;
            body_html = body.body_html;
        }

        // fetch attachment contents
        for att in &attachments {
            if let Some(ext_id) = &att.external_id
                && let Ok(bytes) = provider
                    .download_attachment(&auth_token, &msg.external_id, ext_id)
                    .await
            {
                downloaded_attachments.push((att.clone(), bytes));
            }
        }
    }

    // 4. Construct EML (RFC 822 / MIME)
    let boundary = format!("=_KestrelBoundary_{}", uuid::Uuid::new_v4().simple());
    let alt_boundary = format!("=_KestrelAltBoundary_{}", uuid::Uuid::new_v4().simple());

    let mut eml = String::new();

    // Headers
    let date_str = chrono::DateTime::from_timestamp(msg.date_received, 0)
        .map(|dt| dt.to_rfc2822())
        .unwrap_or_default();

    eml.push_str(&format!("From: {}\r\n", msg.sender_email));
    eml.push_str(&format!("To: {}\r\n", msg.recipients));
    eml.push_str(&format!(
        "Subject: {}\r\n",
        msg.subject.as_deref().unwrap_or("")
    ));
    eml.push_str(&format!("Date: {}\r\n", date_str));
    eml.push_str(&format!("Message-ID: <{}>\r\n", msg.external_id));
    eml.push_str("MIME-Version: 1.0\r\n");
    eml.push_str(&format!(
        "Content-Type: multipart/mixed; boundary=\"{}\"\r\n",
        boundary
    ));
    eml.push_str("\r\n");

    // Body (multipart/alternative)
    eml.push_str(&format!("--{}\r\n", boundary));
    eml.push_str(&format!(
        "Content-Type: multipart/alternative; boundary=\"{}\"\r\n\r\n",
        alt_boundary
    ));

    if let Some(text) = &body_text {
        eml.push_str(&format!("--{}\r\n", alt_boundary));
        eml.push_str("Content-Type: text/plain; charset=utf-8\r\n");
        eml.push_str("Content-Transfer-Encoding: quoted-printable\r\n\r\n");
        // For simplicity, we just use raw text here, though proper Quoted-Printable encoding is ideal
        eml.push_str(text);
        eml.push_str("\r\n");
    }

    if let Some(html) = &body_html {
        eml.push_str(&format!("--{}\r\n", alt_boundary));
        eml.push_str("Content-Type: text/html; charset=utf-8\r\n");
        eml.push_str("Content-Transfer-Encoding: quoted-printable\r\n\r\n");
        eml.push_str(html);
        eml.push_str("\r\n");
    }

    eml.push_str(&format!("--{}--\r\n", alt_boundary));

    // Attachments
    use base64::{Engine as _, engine::general_purpose::STANDARD as b64};
    for (att, bytes) in downloaded_attachments {
        eml.push_str(&format!("--{}\r\n", boundary));
        eml.push_str(&format!(
            "Content-Type: {}; name=\"{}\"\r\n",
            att.content_type, att.filename
        ));
        eml.push_str("Content-Transfer-Encoding: base64\r\n");
        eml.push_str(&format!(
            "Content-Disposition: attachment; filename=\"{}\"\r\n\r\n",
            att.filename
        ));

        let encoded = b64.encode(&bytes);
        // chunk base64 to 76 chars
        for i in (0..encoded.len()).step_by(76) {
            let end = std::cmp::min(i + 76, encoded.len());
            eml.push_str(&encoded[i..end]);
            eml.push_str("\r\n");
        }
    }

    eml.push_str(&format!("--{}--\r\n", boundary));

    Ok(axum::response::Response::builder()
        .status(StatusCode::OK)
        .header(axum::http::header::CONTENT_TYPE, "message/rfc822")
        .header(
            axum::http::header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"message-{}.eml\"", message_id),
        )
        .body(axum::body::Body::from(eml))
        .unwrap())
}

#[derive(serde::Deserialize)]
pub struct BlockSenderRequest {
    pub email: String,
}

pub async fn block_sender(
    State(state): State<AppState>,
    AuthUser { user_id }: AuthUser,
    axum::Json(payload): axum::Json<BlockSenderRequest>,
) -> Result<StatusCode, KestrelError> {
    tracing::info!("User {} blocked sender {}", user_id, payload.email);

    match &state.db {
        crate::db::pool::DbPool::Sqlite(pool) => {
            let filter_repo =
                crate::db::sqlite::filter_repository::SqliteFilterRepository::new(pool.clone());
            filter_repo.block_sender(user_id, &payload.email).await?;
            let msg_repo =
                crate::db::sqlite::message_repository::SqliteMessageRepository::new(pool.clone());
            msg_repo.trash_by_sender(user_id, &payload.email).await?;
        }
        crate::db::pool::DbPool::Postgres(pool) => {
            let filter_repo =
                crate::db::postgres::filter_repository::PostgresFilterRepository::new(pool.clone());
            filter_repo.block_sender(user_id, &payload.email).await?;
            let msg_repo = crate::db::postgres::message_repository::PostgresMessageRepository::new(
                pool.clone(),
            );
            msg_repo.trash_by_sender(user_id, &payload.email).await?;
        }
    }

    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::sanitize_header_filename;

    #[test]
    fn sanitize_header_filename_strips_header_injection_and_path_chars() {
        assert_eq!(
            sanitize_header_filename("report.pdf\r\nX-Injected: \"evil\"/..\\"),
            "report.pdfX-Injected: evil.."
        );
        assert_eq!(sanitize_header_filename("\r\n\"\\"), "attachment");
    }
}
