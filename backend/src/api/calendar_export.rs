use chrono::Utc;
use uuid::Uuid;

use crate::core::error::KestrelError;
use crate::core::models::CalendarEvent;
use crate::core::repository::EventRepository;
use crate::core::types::DbUuid;
use crate::db::pool::DbPool;
use crate::plugins::traits::{CalendarExport, EventPayload};

/// Host-side page size requested during bulk calendar export drains (`K-1598`).
pub const EXPORT_PAGE_LIMIT: u32 = 200;

/// Stop draining after this many consecutive pages without cursor or event progress.
pub const MAX_STALE_PAGES: usize = 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportDrainStats {
    pub pages_fetched: usize,
    pub events_upserted: usize,
    pub final_cursor: String,
    pub completed: bool,
}

pub async fn load_export_cursor(
    db: &DbPool,
    account_id: Uuid,
    calendar_id: Uuid,
) -> Result<String, KestrelError> {
    let row: Option<(String,)> = match db {
        DbPool::Sqlite(pool) => sqlx::query_as(
            "SELECT cursor FROM calendar_export_cursors WHERE account_id = ? AND calendar_id = ?",
        )
        .bind(account_id.to_string())
        .bind(calendar_id.to_string())
        .fetch_optional(pool)
        .await?,
        DbPool::Postgres(pool) => sqlx::query_as(
            "SELECT cursor FROM calendar_export_cursors WHERE account_id = $1 AND calendar_id = $2",
        )
        .bind(account_id)
        .bind(calendar_id)
        .fetch_optional(pool)
        .await?,
    };
    Ok(row.map(|(c,)| c).unwrap_or_default())
}

pub async fn save_export_cursor(
    db: &DbPool,
    account_id: Uuid,
    calendar_id: Uuid,
    cursor: &str,
) -> Result<(), KestrelError> {
    let now = Utc::now().timestamp();
    match db {
        DbPool::Sqlite(pool) => {
            sqlx::query(
                "INSERT INTO calendar_export_cursors (account_id, calendar_id, cursor, updated_at) \
                 VALUES (?, ?, ?, ?) \
                 ON CONFLICT(account_id, calendar_id) DO UPDATE SET \
                 cursor = excluded.cursor, updated_at = excluded.updated_at",
            )
            .bind(account_id.to_string())
            .bind(calendar_id.to_string())
            .bind(cursor)
            .bind(now)
            .execute(pool)
            .await?;
        }
        DbPool::Postgres(pool) => {
            sqlx::query(
                "INSERT INTO calendar_export_cursors (account_id, calendar_id, cursor, updated_at) \
                 VALUES ($1, $2, $3, $4) \
                 ON CONFLICT(account_id, calendar_id) DO UPDATE SET \
                 cursor = EXCLUDED.cursor, updated_at = EXCLUDED.updated_at",
            )
            .bind(account_id)
            .bind(calendar_id)
            .bind(cursor)
            .bind(now)
            .execute(pool)
            .await?;
        }
    }
    Ok(())
}

async fn upsert_exported_event(
    event_repo: &dyn EventRepository,
    account_id: Uuid,
    calendar_id: Uuid,
    payload: EventPayload,
) -> Result<bool, KestrelError> {
    let now = Utc::now().timestamp();
    let existing = event_repo
        .find_by_external_id(account_id, &payload.external_id)
        .await?;

    if let Some(local) = existing {
        let unchanged = local.calendar_id.0 == calendar_id
            && local.title == payload.title
            && local.description == payload.description
            && local.location == payload.location
            && local.start_time == payload.start_time
            && local.end_time == payload.end_time
            && local.is_all_day == payload.is_all_day
            && local.recurrence_rules == payload.recurrence_rules
            && local.organizer_email == payload.organizer_email
            && local.organizer_name == payload.organizer_name
            && local.attendees == payload.attendees
            && local.status == payload.status;
        if unchanged {
            return Ok(false);
        }

        let updated = CalendarEvent {
            id: local.id,
            account_id: local.account_id,
            calendar_id: DbUuid::from(calendar_id),
            external_id: payload.external_id,
            title: payload.title,
            description: payload.description,
            location: payload.location,
            start_time: payload.start_time,
            end_time: payload.end_time,
            is_all_day: payload.is_all_day,
            recurrence_rules: payload.recurrence_rules,
            organizer_email: payload.organizer_email,
            organizer_name: payload.organizer_name,
            attendees: payload.attendees,
            status: payload.status,
            has_conflict: local.has_conflict,
            created_at: local.created_at,
            updated_at: now,
        };
        event_repo.upsert(&updated).await?;
        return Ok(true);
    }

    let event = CalendarEvent {
        id: DbUuid::from(Uuid::new_v4()),
        account_id: DbUuid::from(account_id),
        calendar_id: DbUuid::from(calendar_id),
        external_id: payload.external_id,
        title: payload.title,
        description: payload.description,
        location: payload.location,
        start_time: payload.start_time,
        end_time: payload.end_time,
        is_all_day: payload.is_all_day,
        recurrence_rules: payload.recurrence_rules,
        organizer_email: payload.organizer_email,
        organizer_name: payload.organizer_name,
        attendees: payload.attendees,
        status: payload.status,
        has_conflict: false,
        created_at: now,
        updated_at: now,
    };
    event_repo.upsert(&event).await?;
    Ok(true)
}

/// Drain pages from an opt-in `CalendarExport` provider into `calendar_events`.
///
/// The stored cursor advances only after all events on a page succeed; on error,
/// the previous cursor remains intact so the next run resumes safely.
pub async fn drain_calendar_export(
    db: &DbPool,
    event_repo: &dyn EventRepository,
    exporter: &dyn CalendarExport,
    auth_token: &str,
    account_id: Uuid,
    calendar_id: Uuid,
    calendar_external_id: &str,
) -> Result<ExportDrainStats, Box<dyn std::error::Error + Send + Sync>> {
    let mut cursor = load_export_cursor(db, account_id, calendar_id).await?;
    let mut pages_fetched = 0usize;
    let mut events_upserted = 0usize;
    let mut stale_pages = 0usize;

    loop {
        let page = exporter
            .export_events(auth_token, calendar_external_id, &cursor, EXPORT_PAGE_LIMIT)
            .await?;
        pages_fetched += 1;

        let mut page_upserts = 0usize;
        for payload in page.events {
            if upsert_exported_event(event_repo, account_id, calendar_id, payload).await? {
                page_upserts += 1;
            }
        }
        events_upserted += page_upserts;

        let cursor_advanced = page.next_cursor != cursor;
        save_export_cursor(db, account_id, calendar_id, &page.next_cursor).await?;
        cursor = page.next_cursor;

        if page.complete {
            return Ok(ExportDrainStats {
                pages_fetched,
                events_upserted,
                final_cursor: cursor,
                completed: true,
            });
        }

        if cursor_advanced || page_upserts > 0 {
            stale_pages = 0;
        } else {
            stale_pages += 1;
            if stale_pages >= MAX_STALE_PAGES {
                return Ok(ExportDrainStats {
                    pages_fetched,
                    events_upserted,
                    final_cursor: cursor,
                    completed: false,
                });
            }
        }
    }
}
