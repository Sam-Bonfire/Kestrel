mod common;

use async_trait::async_trait;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use backend::api::calendar_export::{MAX_STALE_PAGES, drain_calendar_export, load_export_cursor};
use backend::api::rate_limit::RateLimiter;
use backend::api::router::{AppState, create_router};
use backend::db::pool::DbPool;
use backend::db::sqlite::event_repository::SqliteEventRepository;
use backend::plugins::manager::PluginManager;
use backend::plugins::traits::{CalendarExport, EventPayload, ExportEventsPage, PluginError};
use common::{seed_account, seed_calendar, setup_test_db};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::sync::{RwLock, broadcast};
use tower::ServiceExt;

fn sample_event(external_id: &str, title: &str, start_time: i64) -> EventPayload {
    EventPayload {
        id: external_id.to_string(),
        external_id: external_id.to_string(),
        title: title.to_string(),
        description: Some("Exported via calendar-export".to_string()),
        location: None,
        start_time,
        end_time: start_time + 3600,
        is_all_day: false,
        recurrence_rules: None,
        organizer_email: None,
        organizer_name: None,
        attendees: None,
        status: Some("confirmed".to_string()),
    }
}

struct FlakyExportProvider {
    fail_on_page_2: AtomicBool,
}

#[async_trait]
impl CalendarExport for FlakyExportProvider {
    async fn export_events(
        &self,
        _auth_token: &str,
        _calendar_external_id: &str,
        cursor: &str,
        _limit: u32,
    ) -> Result<ExportEventsPage, PluginError> {
        let base = 1_760_000_000;
        match cursor {
            "" => Ok(ExportEventsPage {
                events: vec![sample_event("exp-1", "Exported One", base)],
                next_cursor: "page-2".to_string(),
                complete: false,
            }),
            "page-2" => {
                if self.fail_on_page_2.swap(false, Ordering::SeqCst) {
                    return Err(PluginError::from("transient provider error"));
                }
                Ok(ExportEventsPage {
                    events: vec![sample_event("exp-2", "Exported Two", base + 7200)],
                    next_cursor: "page-3".to_string(),
                    complete: false,
                })
            }
            "page-3" => Ok(ExportEventsPage {
                events: vec![sample_event("exp-3", "Exported Three", base + 14400)],
                next_cursor: "done".to_string(),
                complete: true,
            }),
            other => Err(PluginError::from(format!("unexpected cursor: {other}"))),
        }
    }
}

struct StaticCompleteProvider;

#[async_trait]
impl CalendarExport for StaticCompleteProvider {
    async fn export_events(
        &self,
        _auth_token: &str,
        _calendar_external_id: &str,
        _cursor: &str,
        _limit: u32,
    ) -> Result<ExportEventsPage, PluginError> {
        Ok(ExportEventsPage {
            events: vec![sample_event(
                "feed-only-1",
                "Provider-Only Export Event",
                chrono::Utc::now().timestamp() + 3600,
            )],
            next_cursor: "done".to_string(),
            complete: true,
        })
    }
}

struct StaleLoopProvider;

#[async_trait]
impl CalendarExport for StaleLoopProvider {
    async fn export_events(
        &self,
        _auth_token: &str,
        _calendar_external_id: &str,
        cursor: &str,
        _limit: u32,
    ) -> Result<ExportEventsPage, PluginError> {
        Ok(ExportEventsPage {
            events: vec![],
            next_cursor: cursor.to_string(),
            complete: false,
        })
    }
}

#[tokio::test]
async fn drain_resumes_after_mid_run_error_and_is_idempotent() {
    let db = setup_test_db().await;
    let pool = match &db {
        DbPool::Sqlite(p) => p.clone(),
        _ => panic!("Expected SQLite pool"),
    };
    let user_id = uuid::Uuid::new_v4();
    sqlx::query("INSERT INTO users (id, username, password_hash, created_at) VALUES (?, ?, ?, ?)")
        .bind(user_id.to_string())
        .bind("export_user@kestrel.dev")
        .bind("hash")
        .bind(0i64)
        .execute(&pool)
        .await
        .unwrap();
    let account = seed_account(&db, user_id, "google", "Work").await;
    let cal = seed_calendar(&db, account.id.0, "Primary", true).await;
    let event_repo = SqliteEventRepository::new(pool.clone());
    let exporter = FlakyExportProvider {
        fail_on_page_2: AtomicBool::new(true),
    };

    // First run fails on page 2 -> cursor stays at "page-2"
    let first = drain_calendar_export(
        &db,
        &event_repo,
        &exporter,
        "tok",
        account.id.0,
        cal.id.0,
        &cal.external_id,
    )
    .await;
    assert!(first.is_err());
    assert_eq!(
        load_export_cursor(&db, account.id.0, cal.id.0)
            .await
            .unwrap(),
        "page-2"
    );

    // Retry resumes from "page-2" and finishes page 2 + page 3
    let resumed = drain_calendar_export(
        &db,
        &event_repo,
        &exporter,
        "tok",
        account.id.0,
        cal.id.0,
        &cal.external_id,
    )
    .await
    .unwrap();
    assert!(resumed.completed);
    assert_eq!(resumed.pages_fetched, 2);
    assert_eq!(resumed.events_upserted, 2);
    assert_eq!(resumed.final_cursor, "done");

    // Re-running with unchanged provider data upserts nothing new (idempotent)
    let idempotent = drain_calendar_export(
        &db,
        &event_repo,
        &StaticCompleteProvider,
        "tok",
        account.id.0,
        cal.id.0,
        &cal.external_id,
    )
    .await
    .unwrap();
    assert_eq!(idempotent.events_upserted, 1);
    let second = drain_calendar_export(
        &db,
        &event_repo,
        &StaticCompleteProvider,
        "tok",
        account.id.0,
        cal.id.0,
        &cal.external_id,
    )
    .await
    .unwrap();
    assert_eq!(second.events_upserted, 0);

    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM calendar_events")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 4);
}

#[tokio::test]
async fn drain_stops_after_max_stale_pages() {
    let db = setup_test_db().await;
    let pool = match &db {
        DbPool::Sqlite(p) => p.clone(),
        _ => panic!("Expected SQLite pool"),
    };
    let user_id = uuid::Uuid::new_v4();
    sqlx::query("INSERT INTO users (id, username, password_hash, created_at) VALUES (?, ?, ?, ?)")
        .bind(user_id.to_string())
        .bind("stale_user@kestrel.dev")
        .bind("hash")
        .bind(0i64)
        .execute(&pool)
        .await
        .unwrap();
    let account = seed_account(&db, user_id, "google", "Work").await;
    let cal = seed_calendar(&db, account.id.0, "Primary", true).await;
    let event_repo = SqliteEventRepository::new(pool);

    let stats = drain_calendar_export(
        &db,
        &event_repo,
        &StaleLoopProvider,
        "tok",
        account.id.0,
        cal.id.0,
        &cal.external_id,
    )
    .await
    .unwrap();
    assert!(!stats.completed);
    assert_eq!(stats.pages_fetched, MAX_STALE_PAGES);
}

#[tokio::test]
async fn exported_provider_only_event_appears_in_ics_feed() {
    let db = setup_test_db().await;
    let pool = match &db {
        DbPool::Sqlite(p) => p.clone(),
        _ => panic!("Expected SQLite pool"),
    };
    let plugin_manager = Arc::new(RwLock::new(PluginManager::new()));
    let (sync_tx, _) = broadcast::channel(16);
    let (sync_job_tx, _) = tokio::sync::mpsc::channel(16);
    let state = AppState {
        db: db.clone(),
        jwt_secret: "test_jwt_secret_for_export_feed_test".to_string(),
        vault_secret: "test_vault_secret_for_export_feed_test".to_string(),
        vault_old_secret: None,
        plugin_manager,
        sync_tx,
        sync_job_tx,
        auth_rate_limiter: RateLimiter::new(100, Duration::from_secs(60)),
        general_rate_limiter: RateLimiter::new(100, Duration::from_secs(60)),
    };
    let app = create_router(state);

    let register = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/register")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "username": "feed_export@kestrel.dev",
                        "password": "Password123!"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(register.status(), StatusCode::CREATED);

    let token_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/token")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "username": "feed_export@kestrel.dev",
                        "password": "Password123!"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let token_json: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(token_res.into_body(), 65536)
            .await
            .unwrap(),
    )
    .unwrap();
    let token = token_json["token"].as_str().unwrap();
    let user_id = uuid::Uuid::parse_str(token_json["user_id"].as_str().unwrap()).unwrap();

    let account = seed_account(&db, user_id, "google", "Work").await;
    let cal = seed_calendar(&db, account.id.0, "Primary", true).await;

    let event_repo = SqliteEventRepository::new(pool);
    drain_calendar_export(
        &db,
        &event_repo,
        &StaticCompleteProvider,
        "tok",
        account.id.0,
        cal.id.0,
        &cal.external_id,
    )
    .await
    .unwrap();

    let create_feed = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/calendars/{}/feed", cal.id.0))
                .header("authorization", format!("Bearer {}", token))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create_feed.status(), StatusCode::OK);
    let feed_json: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(create_feed.into_body(), 65536)
            .await
            .unwrap(),
    )
    .unwrap();
    let url = feed_json["url"].as_str().unwrap();
    let path_and_query = url
        .split_once("://")
        .and_then(|(_, rest)| rest.split_once('/'))
        .map(|(_, pq)| format!("/{pq}"))
        .unwrap();

    let feed_res = app
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(&path_and_query)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(feed_res.status(), StatusCode::OK);
    let ics = String::from_utf8(
        axum::body::to_bytes(feed_res.into_body(), 65536)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(ics.contains("Provider-Only Export Event"));
}
