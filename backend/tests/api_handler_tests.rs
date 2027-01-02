mod common;

use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use backend::api::rate_limit::RateLimiter;
use backend::api::router::{AppState, create_router};
use backend::core::models::SettingsPayload;
use backend::plugins::manager::PluginManager;
use common::{TEST_SECRET, seed_account, seed_calendar, seed_contact, seed_message, setup_test_db};
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{RwLock, broadcast};
use tower::ServiceExt;

/// Helper to create a test AppState with in-memory SQLite
async fn create_test_state() -> AppState {
    let db = setup_test_db().await;
    let jwt_secret = TEST_SECRET.to_string();
    let plugin_manager = Arc::new(RwLock::new(PluginManager::new()));
    let (sync_tx, _) = broadcast::channel(100);
    let (sync_job_tx, _) = tokio::sync::mpsc::channel(100);

    AppState {
        db,
        jwt_secret,
        vault_secret: TEST_SECRET.to_string(),
        vault_old_secret: None,
        plugin_manager,
        sync_tx,
        sync_job_tx,
        auth_rate_limiter: RateLimiter::new(1000, Duration::from_secs(60)),
        general_rate_limiter: RateLimiter::new(1000, Duration::from_secs(60)),
    }
}

/// Register a test user and return (user_id_str, token_str)
async fn register_and_get_token(app: &axum::Router, username: &str) -> (String, String) {
    let register_payload = json!({
        "username": username,
        "password": "Password123!"
    });

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/register")
                .header("content-type", "application/json")
                .body(Body::from(register_payload.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let body = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    let reg_json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let user_id = reg_json["user_id"].as_str().unwrap().to_string();

    let token_payload = json!({
        "username": username,
        "password": "Password123!"
    });

    let token_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/token")
                .header("content-type", "application/json")
                .body(Body::from(token_payload.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(token_res.status(), StatusCode::OK);
    let body = axum::body::to_bytes(token_res.into_body(), usize::MAX)
        .await
        .unwrap();
    let token_json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let token = token_json["token"].as_str().unwrap().to_string();

    (user_id, token)
}

// === Health Endpoint Tests ===

#[tokio::test]
async fn test_health_check_returns_200() {
    let state = create_test_state().await;
    let app = create_router(state);

    let response = app
        .oneshot(
            Request::builder()
                .uri("/api/v1/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["status"], "ok");
}

// === Auth & User Lifecycle Tests ===

#[tokio::test]
async fn test_auth_me_endpoint() {
    let state = create_test_state().await;
    let app = create_router(state);
    let (user_id, token) = register_and_get_token(&app, "me_user@kestrel.dev").await;

    let response = app
        .oneshot(
            Request::builder()
                .uri("/api/v1/auth/me")
                .header("authorization", format!("Bearer {}", token))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["user_id"], user_id);
}

#[tokio::test]
async fn test_list_providers_is_public() {
    let state = create_test_state().await;
    let app = create_router(state);

    let response = app
        .oneshot(
            Request::builder()
                .uri("/api/v1/providers")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert!(json["providers"].as_array().is_some());
}

// === Message Handler Tests ===

#[tokio::test]
async fn test_messages_crud_and_actions() {
    let state = create_test_state().await;
    let app = create_router(state.clone());
    let (user_id, token) = register_and_get_token(&app, "msg_handler@kestrel.dev").await;
    let user_uuid = uuid::Uuid::parse_str(&user_id).unwrap();

    // Seed account & messages directly in state.db
    let account = seed_account(&state.db, user_uuid, "gmail", "Work Gmail").await;
    let msg1 = seed_message(
        &state.db,
        account.id.0,
        "Quarterly Roadmap Review",
        "lead@company.com",
        "Please find the attached Q3 roadmap.",
        Some("inbox"),
        false,
    )
    .await;
    let msg2 = seed_message(
        &state.db,
        account.id.0,
        "Weekly Newsletter",
        "news@tech.io",
        "Top engineering stories of the week.",
        Some("inbox"),
        true,
    )
    .await;

    // 1. List messages
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/messages")
                .header("authorization", format!("Bearer {}", token))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::OK);
    let body = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let messages = json["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 2);
    assert_eq!(json["total"], 2);

    // 2. Get message detail
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/messages/{}", msg1.id.0))
                .header("authorization", format!("Bearer {}", token))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::OK);
    let body = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    let msg_json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(msg_json["subject"], "Quarterly Roadmap Review");
    assert_eq!(msg_json["sender_email"], "lead@company.com");
    assert_eq!(msg_json["is_read"], false);

    // 3. Mark as read
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/messages/{}/read", msg1.id.0))
                .header("authorization", format!("Bearer {}", token))
                .header("content-type", "application/json")
                .body(Body::from(json!({"read": true}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NO_CONTENT);

    // 4. Toggle star
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/messages/{}/star", msg1.id.0))
                .header("authorization", format!("Bearer {}", token))
                .header("content-type", "application/json")
                .body(Body::from(json!({"is_starred": true}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NO_CONTENT);

    // 5. Update labels
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/messages/{}/labels", msg1.id.0))
                .header("authorization", format!("Bearer {}", token))
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"labels": ["inbox", "important", "work"]}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NO_CONTENT);

    // 6. Bulk action (archive both messages)
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/messages/bulk")
                .header("authorization", format!("Bearer {}", token))
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "message_ids": [msg1.id.0, msg2.id.0],
                        "action": "archive"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
}

// === Calendar & Event Handler Tests ===

#[tokio::test]
async fn test_calendar_and_event_full_lifecycle() {
    let state = create_test_state().await;
    let app = create_router(state.clone());
    let (user_id, token) = register_and_get_token(&app, "cal_handler@kestrel.dev").await;
    let user_uuid = uuid::Uuid::parse_str(&user_id).unwrap();

    // Seed account & calendar
    let account = seed_account(&state.db, user_uuid, "google", "Google Calendar").await;
    let cal = seed_calendar(&state.db, account.id.0, "Engineering", true).await;

    // 1. List calendars
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/calendars")
                .header("authorization", format!("Bearer {}", token))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::OK);
    let body = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let cals = json["calendars"].as_array().unwrap();
    assert_eq!(cals.len(), 1);
    assert_eq!(cals[0]["name"], "Engineering");

    // 2. Create event in valid calendar
    let now = chrono::Utc::now().timestamp();
    let create_payload = json!({
        "calendar_id": cal.id.0,
        "title": "Architecture Deep-Dive",
        "description": "Discuss Rust Axum & Specta architecture",
        "location": "Conf Room 3B",
        "start_time": now + 3600,
        "end_time": now + 7200,
        "is_all_day": false,
        "attendees": r#"[{"name": "Lead", "email": "lead@kestrel.dev", "status": "accepted"}]"#
    });

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/events")
                .header("authorization", format!("Bearer {}", token))
                .header("content-type", "application/json")
                .body(Body::from(create_payload.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::CREATED);
    let body = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    let ev_json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let event_id = ev_json["id"].as_str().unwrap().to_string();
    assert!(!event_id.is_empty());

    // 3. Query events with range parameters
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/v1/events?start_time={}&end_time={}",
                    now,
                    now + 10000
                ))
                .header("authorization", format!("Bearer {}", token))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::OK);
    let body = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    let list_json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let events = list_json["events"].as_array().unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["title"], "Architecture Deep-Dive");
    assert_eq!(
        events[0]["description"],
        "Discuss Rust Axum & Specta architecture"
    );
    assert_eq!(events[0]["calendar_color"], "#4F46E5");
    assert!(
        events[0]["attendees"]
            .as_str()
            .unwrap()
            .contains("lead@kestrel.dev")
    );
    assert!(
        events[0]["occurrence_id"]
            .as_str()
            .unwrap()
            .starts_with(event_id.as_str())
    );

    // 4. Update the event
    let update_payload = json!({
        "calendar_id": cal.id.0,
        "title": "Architecture Deep-Dive (Rescheduled)",
        "start_time": now + 4000,
        "end_time": now + 7600
    });

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/v1/events/{}", event_id))
                .header("authorization", format!("Bearer {}", token))
                .header("content-type", "application/json")
                .body(Body::from(update_payload.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::OK);

    // 5. Delete the event
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/v1/events/{}", event_id))
                .header("authorization", format!("Bearer {}", token))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::NO_CONTENT);
}

// === Contacts Search Handler Test ===

#[tokio::test]
async fn test_contacts_search_endpoint() {
    let state = create_test_state().await;
    let app = create_router(state.clone());
    let (user_id, token) = register_and_get_token(&app, "contact_api@kestrel.dev").await;
    let user_uuid = uuid::Uuid::parse_str(&user_id).unwrap();

    let account = seed_account(&state.db, user_uuid, "gmail", "Personal").await;
    seed_contact(
        &state.db,
        account.id.0,
        "Sarah Connor",
        "sarah@resistance.org",
    )
    .await;
    seed_contact(
        &state.db,
        account.id.0,
        "John Connor",
        "john@resistance.org",
    )
    .await;

    let res = app
        .oneshot(
            Request::builder()
                .uri("/api/contacts/search?q=Sarah")
                .header("authorization", format!("Bearer {}", token))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::OK);
    let body = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let contacts = json.as_array().unwrap();
    assert_eq!(contacts.len(), 1);
    assert_eq!(contacts[0]["name"], "Sarah Connor");
}

// === Settings Handler Tests ===

#[tokio::test]
async fn test_get_and_put_settings_full_cycle() {
    let state = create_test_state().await;
    let app = create_router(state.clone());
    let (_, token) = register_and_get_token(&app, "settings_user@kestrel.dev").await;

    // 1. Initial GET /api/settings should be default
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/settings")
                .header("Authorization", format!("Bearer {}", token))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    let settings_resp: SettingsPayload = serde_json::from_slice(&body).unwrap();
    assert_eq!(settings_resp, SettingsPayload::default());

    // 2. PUT /api/settings with partial updates
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/settings")
                .header("Authorization", format!("Bearer {}", token))
                .header("Content-Type", "application/json")
                .body(Body::from(
                    json!({
                        "mailDenseMode": true,
                        "syncInterval": 600
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // 3. GET /api/settings again to verify persistence
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/settings")
                .header("Authorization", format!("Bearer {}", token))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    let settings_resp: SettingsPayload = serde_json::from_slice(&body).unwrap();
    assert_eq!(settings_resp.mail_dense_mode, Some(true));
    assert_eq!(settings_resp.sync_interval, Some(600));
}

#[tokio::test]
async fn test_settings_notification_and_ai_merge() {
    let state = create_test_state().await;
    let app = create_router(state.clone());
    let (_, token) = register_and_get_token(&app, "settings_prefs@kestrel.dev").await;

    // PUT notification prefs plus one AI toggle.
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/settings")
                .header("Authorization", format!("Bearer {}", token))
                .header("Content-Type", "application/json")
                .body(Body::from(
                    json!({
                        "notificationPrefs": {
                            "quietByDefault": true,
                            "quietHoursStart": "22:00",
                            "quietHoursEnd": "07:00",
                            "loudContacts": ["boss@example.com"],
                            "loudThreads": []
                        },
                        "aiToggles": {
                            "sort": true,
                            "eventDraft": false,
                            "digest": false,
                            "predraft": false,
                            "newlabel": false
                        }
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // Unrelated PUT must preserve them (merge, not replace).
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/settings")
                .header("Authorization", format!("Bearer {}", token))
                .header("Content-Type", "application/json")
                .body(Body::from(json!({ "theme": "dark" }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/settings")
                .header("Authorization", format!("Bearer {}", token))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    let settings_resp: SettingsPayload = serde_json::from_slice(&body).unwrap();
    let notif = settings_resp.notification_prefs.expect("prefs persist");
    assert!(notif.quiet_by_default);
    assert_eq!(notif.quiet_hours_start.as_deref(), Some("22:00"));
    assert_eq!(notif.loud_contacts, vec!["boss@example.com".to_string()]);
    assert!(settings_resp.ai_toggles.expect("toggles persist").sort);
    assert_eq!(settings_resp.theme.as_deref(), Some("dark"));
}

#[tokio::test]
async fn test_settings_notification_validation_and_isolation() {
    let state = create_test_state().await;
    let app = create_router(state.clone());
    let (_, token) = register_and_get_token(&app, "settings_prefs2@kestrel.dev").await;

    async fn put_settings(app: &axum::Router, token: &str, value: serde_json::Value) -> StatusCode {
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri("/api/settings")
                    .header("Authorization", format!("Bearer {}", token))
                    .header("Content-Type", "application/json")
                    .body(Body::from(value.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        res.status()
    }

    // Seed aiToggles first.
    assert_eq!(
        put_settings(
            &app,
            &token,
            json!({ "aiToggles": {
                "sort": false, "eventDraft": true, "digest": false,
                "predraft": false, "newlabel": false
            } })
        )
        .await,
        StatusCode::OK
    );

    // Malformed quiet bound is rejected and stores nothing.
    assert_eq!(
        put_settings(
            &app,
            &token,
            json!({ "notificationPrefs": {
                "quietByDefault": true, "quietHoursStart": "25:99",
                "quietHoursEnd": null, "loudContacts": [], "loudThreads": []
            } })
        )
        .await,
        StatusCode::BAD_REQUEST
    );

    // notificationPrefs-only PUT preserves aiToggles and normalizes loud lists.
    assert_eq!(
        put_settings(
            &app,
            &token,
            json!({ "notificationPrefs": {
                "quietByDefault": true, "quietHoursStart": "22:00",
                "quietHoursEnd": "07:00",
                "loudContacts": [" Boss@Example.com ", "boss@example.com", ""],
                "loudThreads": ["t1", "t1"]
            } })
        )
        .await,
        StatusCode::OK
    );

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/settings")
                .header("Authorization", format!("Bearer {}", token))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    let settings_resp: SettingsPayload = serde_json::from_slice(&body).unwrap();
    let notif = settings_resp.notification_prefs.expect("prefs persist");
    assert_eq!(notif.loud_contacts, vec!["boss@example.com".to_string()]);
    assert_eq!(notif.loud_threads, vec!["t1".to_string()]);
    assert!(
        settings_resp
            .ai_toggles
            .expect("toggles survive")
            .event_draft
    );
}

// === Security & Multi-Tenant Isolation Tests ===

#[tokio::test]
async fn test_unauthenticated_requests_rejected() {
    let state = create_test_state().await;
    let app = create_router(state);

    let endpoints = vec![
        ("/api/v1/messages", "GET"),
        ("/api/v1/calendars", "GET"),
        ("/api/v1/events", "GET"),
        ("/api/settings", "GET"),
        ("/api/v1/accounts", "GET"),
        ("/api/contacts/search?q=test", "GET"),
        ("/api/v1/search?q=test", "GET"),
    ];

    for (uri, method) in endpoints {
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(uri)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(
            res.status(),
            StatusCode::UNAUTHORIZED,
            "Endpoint {} should require authentication",
            uri
        );
    }
}

#[tokio::test]
async fn test_multi_tenant_isolation() {
    let state = create_test_state().await;
    let app = create_router(state.clone());

    let (user_a, token_a) = register_and_get_token(&app, "user_a@kestrel.dev").await;
    let (_user_b, token_b) = register_and_get_token(&app, "user_b@kestrel.dev").await;

    let user_a_uuid = uuid::Uuid::parse_str(&user_a).unwrap();
    let account_a = seed_account(&state.db, user_a_uuid, "gmail", "User A Account").await;
    let msg_a = seed_message(
        &state.db,
        account_a.id.0,
        "Private User A Secret",
        "user_a@kestrel.dev",
        "Secret content for user A only",
        None,
        false,
    )
    .await;

    // User A can read own message
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/messages/{}", msg_a.id.0))
                .header("authorization", format!("Bearer {}", token_a))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // User B cannot read User A's message (returns 404)
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/messages/{}", msg_a.id.0))
                .header("authorization", format!("Bearer {}", token_b))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn test_webhooks_ingestion() {
    // Without a loaded provider plugin the endpoint must not claim success:
    // unknown providers return 404 instead of a spoofable 200.
    let state = create_test_state().await;
    let app = create_router(state);

    let google_payload = json!({
        "message": {
            "data": "eyJlbWFpbEFkZHJlc3MiOiJkZW1vQGxvY2FsIiwiaGlzdG9yeUlkIjoiMTIzNCJ9",
            "messageId": "msg-001"
        }
    });

    let res = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/webhooks/google")
                .header("content-type", "application/json")
                .body(Body::from(google_payload.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn test_revision_restore_message() {
    use backend::core::models::HistoricalRevision;
    use backend::core::repository::HistoricalRevisionRepository;
    use backend::core::types::DbUuid;
    use backend::db::pool::DbPool;
    use backend::db::sqlite::revision_repository::SqliteRevisionRepository;

    let state = create_test_state().await;
    let app = create_router(state.clone());
    let (user_id, token) = register_and_get_token(&app, "revision_user@kestrel.dev").await;
    let user_uuid = uuid::Uuid::parse_str(&user_id).unwrap();
    let account = seed_account(&state.db, user_uuid, "gmail", "Work Gmail").await;
    let msg = seed_message(
        &state.db,
        account.id.0,
        "Original Subject",
        "lead@company.com",
        "Body here.",
        Some("inbox"),
        false,
    )
    .await;

    let pool = match &state.db {
        DbPool::Sqlite(p) => p.clone(),
        _ => panic!("Expected SQLite pool in test suite"),
    };
    let revision_id = uuid::Uuid::new_v4();
    SqliteRevisionRepository::new(pool.clone())
        .create(&HistoricalRevision {
            id: DbUuid::from(revision_id),
            resource_type: "message".to_string(),
            resource_id: msg.id,
            serialized_payload: serde_json::json!({
                "subject": "Restored Subject",
                "is_read": true,
            })
            .to_string(),
            revision_number: 1,
            created_at: chrono::Utc::now().timestamp(),
        })
        .await
        .unwrap();

    sqlx::query("UPDATE messages SET has_conflict = 1 WHERE id = ?")
        .bind(msg.id.0.to_string())
        .execute(&pool)
        .await
        .unwrap();

    // 1. Restore applies payload fields to the message
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/revisions/{}/restore", revision_id))
                .header("Authorization", format!("Bearer {}", token))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    let restore_json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let fields = restore_json["restored_fields"].as_array().unwrap();
    assert!(fields.iter().any(|f| f == "subject"));
    assert!(fields.iter().any(|f| f == "is_read"));

    // 2. Message reflects restored values
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/messages/{}", msg.id.0))
                .header("Authorization", format!("Bearer {}", token))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    let msg_json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(msg_json["subject"], "Restored Subject");
    assert_eq!(msg_json["is_read"], true);
    // Restoring resolves the conflict flagged by sync.
    assert_eq!(msg_json["has_conflict"], false);

    // 3. Unknown revision id returns 404
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!(
                    "/api/v1/revisions/{}/restore",
                    uuid::Uuid::new_v4()
                ))
                .header("Authorization", format!("Bearer {}", token))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);

    // 4. Malformed revision id returns 400
    let res = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/revisions/not-a-uuid/restore")
                .header("Authorization", format!("Bearer {}", token))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
}
/// Stub provider whose sends always fail with a transport error.
struct NetworkFailProvider;

#[async_trait::async_trait]
impl backend::plugins::traits::ProviderBranding for NetworkFailProvider {
    fn get_branding(&self) -> backend::plugins::traits::BrandingPayload {
        backend::plugins::traits::BrandingPayload {
            name: "Stub".to_string(),
            button_text: "Stub".to_string(),
            button_color: "#000".to_string(),
            icon_svg: String::new(),
            hosts: vec![],
        }
    }
}

#[async_trait::async_trait]
impl backend::plugins::traits::MailProvider for NetworkFailProvider {
    async fn sync_mail(
        &self,
        _auth_token: &str,
        _cursor: Option<&str>,
    ) -> Result<backend::plugins::traits::SyncResult, backend::plugins::traits::PluginError> {
        Ok(backend::plugins::traits::SyncResult {
            messages: vec![],
            next_cursor: String::new(),
        })
    }

    async fn fetch_message_body(
        &self,
        _auth_token: &str,
        _external_id: &str,
    ) -> Result<backend::plugins::traits::MessageBody, backend::plugins::traits::PluginError> {
        Err(backend::plugins::traits::PluginError::from(
            "not implemented",
        ))
    }

    async fn download_attachment(
        &self,
        _auth_token: &str,
        _external_message_id: &str,
        _external_attachment_id: &str,
    ) -> Result<Vec<u8>, backend::plugins::traits::PluginError> {
        Err(backend::plugins::traits::PluginError::from(
            "not implemented",
        ))
    }

    async fn send_message(
        &self,
        _auth_token: &str,
        _payload: backend::plugins::traits::SendMessagePayload,
    ) -> Result<(), backend::plugins::traits::PluginError> {
        Err(backend::plugins::traits::PluginError::from(
            "connection timed out after 30s",
        ))
    }

    async fn get_vacation(
        &self,
        _auth_token: &str,
    ) -> Result<backend::plugins::traits::VacationSettings, backend::plugins::traits::PluginError>
    {
        Ok(backend::plugins::traits::VacationSettings {
            enabled: false,
            subject: None,
            body_text: String::new(),
            start_time: None,
            end_time: None,
        })
    }

    async fn set_vacation(
        &self,
        _auth_token: &str,
        _settings: backend::plugins::traits::VacationSettings,
    ) -> Result<(), backend::plugins::traits::PluginError> {
        Ok(())
    }
}

#[async_trait::async_trait]
impl backend::plugins::traits::CalendarProvider for NetworkFailProvider {
    async fn fetch_calendars(
        &self,
        _auth_token: &str,
    ) -> Result<Vec<backend::plugins::traits::CalendarPayload>, backend::plugins::traits::PluginError>
    {
        Ok(vec![])
    }

    async fn fetch_events(
        &self,
        _auth_token: &str,
        _start_time: i64,
        _end_time: i64,
    ) -> Result<Vec<backend::plugins::traits::EventPayload>, backend::plugins::traits::PluginError>
    {
        Ok(vec![])
    }

    async fn mutate_event(
        &self,
        _auth_token: &str,
        _action: &str,
        _payload: &backend::plugins::traits::EventPayload,
    ) -> Result<(), backend::plugins::traits::PluginError> {
        Ok(())
    }

    async fn delete_event(
        &self,
        _auth_token: &str,
        _external_id: &str,
    ) -> Result<(), backend::plugins::traits::PluginError> {
        Ok(())
    }

    async fn query_freebusy(
        &self,
        _auth_token: &str,
        _emails: &[String],
        _start_time: i64,
        _end_time: i64,
    ) -> Result<Vec<backend::plugins::traits::BusyBlock>, backend::plugins::traits::PluginError>
    {
        Ok(vec![])
    }
}

#[async_trait::async_trait]
impl backend::plugins::traits::WebhookHandler for NetworkFailProvider {
    async fn handle_webhook(
        &self,
        _webhook_secret: &str,
        _query_params: Vec<(String, String)>,
        _body: Vec<u8>,
    ) -> Result<backend::plugins::traits::WebhookResult, backend::plugins::traits::PluginError>
    {
        Err(backend::plugins::traits::PluginError::from(
            "not implemented",
        ))
    }
}

impl backend::plugins::traits::ProviderPlugin for NetworkFailProvider {
    fn id(&self) -> &str {
        "gmail"
    }
}

async fn create_test_state_with_stub() -> AppState {
    use backend::plugins::manager::PluginManager;

    let db = setup_test_db().await;
    let jwt_secret = TEST_SECRET.to_string();
    let mut manager = PluginManager::new();
    manager.register(Box::new(NetworkFailProvider));
    let plugin_manager = Arc::new(RwLock::new(manager));
    let (sync_tx, _) = broadcast::channel(100);
    let (sync_job_tx, _) = tokio::sync::mpsc::channel(100);

    AppState {
        db,
        jwt_secret,
        vault_secret: TEST_SECRET.to_string(),
        vault_old_secret: None,
        plugin_manager,
        sync_tx,
        sync_job_tx,
        auth_rate_limiter: RateLimiter::new(1000, Duration::from_secs(60)),
        general_rate_limiter: RateLimiter::new(1000, Duration::from_secs(60)),
    }
}

#[tokio::test]
async fn test_send_interceptor_queues_on_network_failure() {
    let state = create_test_state_with_stub().await;
    let app = create_router(state.clone());
    let (user_id, token) = register_and_get_token(&app, "outbox_user@kestrel.dev").await;
    let user_uuid = uuid::Uuid::parse_str(&user_id).unwrap();
    let account = seed_account(&state.db, user_uuid, "gmail", "Work Gmail").await;

    let send_payload = serde_json::json!({
        "account_id": account.id.0,
        "to": ["friend@example.com"],
        "subject": "Queued hello",
        "body_text": "Will send later.",
    });

    // 1. Transport failure queues instead of 502
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/messages/send")
                .header("Authorization", format!("Bearer {}", token))
                .header("content-type", "application/json")
                .body(Body::from(send_payload.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    let send_json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(send_json["queued"], true);

    // 2. Queue row persisted with the request payload
    let pool = match &state.db {
        backend::db::pool::DbPool::Sqlite(p) => p.clone(),
        _ => panic!("Expected SQLite pool in test suite"),
    };
    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM offline_queue WHERE action = 'send-message'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(count, 1);
}

#[tokio::test]
async fn test_send_non_network_failure_still_fails() {
    // Empty plugin manager: "Plugin not loaded" is not a network error.
    let state = create_test_state().await;
    let app = create_router(state.clone());
    let (user_id, token) = register_and_get_token(&app, "outbox_fail_user@kestrel.dev").await;
    let user_uuid = uuid::Uuid::parse_str(&user_id).unwrap();
    let account = seed_account(&state.db, user_uuid, "gmail", "Work Gmail").await;

    let send_payload = serde_json::json!({
        "account_id": account.id.0,
        "to": ["friend@example.com"],
        "subject": "Doomed hello",
        "body_text": "Will fail.",
    });

    let res = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/messages/send")
                .header("Authorization", format!("Bearer {}", token))
                .header("content-type", "application/json")
                .body(Body::from(send_payload.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    // Missing plugin surfaces as Internal (500), never queued.
    assert_eq!(res.status(), StatusCode::INTERNAL_SERVER_ERROR);

    let pool = match &state.db {
        backend::db::pool::DbPool::Sqlite(p) => p.clone(),
        _ => panic!("Expected SQLite pool in test suite"),
    };
    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM offline_queue WHERE action = 'send-message'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(count, 0);
}
struct ScriptedProvider {
    fail_send: bool,
}

#[async_trait::async_trait]
impl backend::plugins::traits::ProviderBranding for ScriptedProvider {
    fn get_branding(&self) -> backend::plugins::traits::BrandingPayload {
        backend::plugins::traits::BrandingPayload {
            name: "Stub".to_string(),
            button_text: "Stub".to_string(),
            button_color: "#000".to_string(),
            icon_svg: String::new(),
            hosts: vec![],
        }
    }
}

#[async_trait::async_trait]
impl backend::plugins::traits::MailProvider for ScriptedProvider {
    async fn sync_mail(
        &self,
        _auth_token: &str,
        _cursor: Option<&str>,
    ) -> Result<backend::plugins::traits::SyncResult, backend::plugins::traits::PluginError> {
        Ok(backend::plugins::traits::SyncResult {
            messages: vec![],
            next_cursor: String::new(),
        })
    }

    async fn fetch_message_body(
        &self,
        _auth_token: &str,
        _external_id: &str,
    ) -> Result<backend::plugins::traits::MessageBody, backend::plugins::traits::PluginError> {
        Err(backend::plugins::traits::PluginError::from(
            "not implemented",
        ))
    }

    async fn download_attachment(
        &self,
        _auth_token: &str,
        _external_message_id: &str,
        _external_attachment_id: &str,
    ) -> Result<Vec<u8>, backend::plugins::traits::PluginError> {
        Err(backend::plugins::traits::PluginError::from(
            "not implemented",
        ))
    }

    async fn send_message(
        &self,
        _auth_token: &str,
        _payload: backend::plugins::traits::SendMessagePayload,
    ) -> Result<(), backend::plugins::traits::PluginError> {
        if self.fail_send {
            return Err(backend::plugins::traits::PluginError::from(
                "connection timed out",
            ));
        }
        Ok(())
    }

    async fn get_vacation(
        &self,
        _auth_token: &str,
    ) -> Result<backend::plugins::traits::VacationSettings, backend::plugins::traits::PluginError>
    {
        Ok(backend::plugins::traits::VacationSettings {
            enabled: false,
            subject: None,
            body_text: String::new(),
            start_time: None,
            end_time: None,
        })
    }

    async fn set_vacation(
        &self,
        _auth_token: &str,
        _settings: backend::plugins::traits::VacationSettings,
    ) -> Result<(), backend::plugins::traits::PluginError> {
        Ok(())
    }
}

#[async_trait::async_trait]
impl backend::plugins::traits::CalendarProvider for ScriptedProvider {
    async fn fetch_calendars(
        &self,
        _auth_token: &str,
    ) -> Result<Vec<backend::plugins::traits::CalendarPayload>, backend::plugins::traits::PluginError>
    {
        Ok(vec![])
    }

    async fn fetch_events(
        &self,
        _auth_token: &str,
        _start_time: i64,
        _end_time: i64,
    ) -> Result<Vec<backend::plugins::traits::EventPayload>, backend::plugins::traits::PluginError>
    {
        Ok(vec![])
    }

    async fn mutate_event(
        &self,
        _auth_token: &str,
        _action: &str,
        _payload: &backend::plugins::traits::EventPayload,
    ) -> Result<(), backend::plugins::traits::PluginError> {
        Ok(())
    }

    async fn delete_event(
        &self,
        _auth_token: &str,
        _external_id: &str,
    ) -> Result<(), backend::plugins::traits::PluginError> {
        Ok(())
    }

    async fn query_freebusy(
        &self,
        _auth_token: &str,
        _emails: &[String],
        _start_time: i64,
        _end_time: i64,
    ) -> Result<Vec<backend::plugins::traits::BusyBlock>, backend::plugins::traits::PluginError>
    {
        Ok(vec![])
    }
}

#[async_trait::async_trait]
impl backend::plugins::traits::WebhookHandler for ScriptedProvider {
    async fn handle_webhook(
        &self,
        _webhook_secret: &str,
        _query_params: Vec<(String, String)>,
        _body: Vec<u8>,
    ) -> Result<backend::plugins::traits::WebhookResult, backend::plugins::traits::PluginError>
    {
        Err(backend::plugins::traits::PluginError::from(
            "not implemented",
        ))
    }
}

impl backend::plugins::traits::ProviderPlugin for ScriptedProvider {
    fn id(&self) -> &str {
        "gmail"
    }
}

async fn seed_queued_send(state: &AppState, account_id: uuid::Uuid, subject: &str) {
    let pool = match &state.db {
        backend::db::pool::DbPool::Sqlite(p) => p.clone(),
        _ => panic!("Expected SQLite pool in test suite"),
    };
    let payload = serde_json::json!({
        "account_id": account_id,
        "to": ["friend@example.com"],
        "subject": subject,
        "body_text": "Queued body.",
    })
    .to_string();
    sqlx::query(
        "INSERT INTO offline_queue (action, resource_type, resource_id, payload, retry_count, next_attempt_at) \
         VALUES ('send-message', 'message', ?, ?, 0, 0)",
    )
    .bind(uuid::Uuid::new_v4().to_string())
    .bind(payload)
    .execute(&pool)
    .await
    .unwrap();
}

async fn state_with_scripted_provider(fail_send: bool) -> AppState {
    use backend::plugins::manager::PluginManager;

    let db = setup_test_db().await;
    let mut manager = PluginManager::new();
    manager.register(Box::new(ScriptedProvider { fail_send }));
    AppState {
        db,
        jwt_secret: TEST_SECRET.to_string(),
        vault_secret: TEST_SECRET.to_string(),
        vault_old_secret: None,
        plugin_manager: Arc::new(RwLock::new(manager)),
        sync_tx: broadcast::channel(100).0,
        sync_job_tx: tokio::sync::mpsc::channel(100).0,
        auth_rate_limiter: RateLimiter::new(1000, Duration::from_secs(60)),
        general_rate_limiter: RateLimiter::new(1000, Duration::from_secs(60)),
    }
}

#[tokio::test]
async fn test_outbox_replay_delivers_and_clears() {
    let state = state_with_scripted_provider(false).await;
    let app = create_router(state.clone());
    let (user_id, _) = register_and_get_token(&app, "replay_ok@kestrel.dev").await;
    let user_uuid = uuid::Uuid::parse_str(&user_id).unwrap();
    let account = seed_account(&state.db, user_uuid, "gmail", "Work Gmail").await;
    seed_queued_send(&state, account.id.0, "Replay me").await;

    let replayed = backend::api::outbox_worker::process_outbox_once(
        &state.db,
        &state.plugin_manager,
        TEST_SECRET,
    )
    .await
    .unwrap();
    assert_eq!(replayed, 1);

    let pool = match &state.db {
        backend::db::pool::DbPool::Sqlite(p) => p.clone(),
        _ => panic!("Expected SQLite pool in test suite"),
    };
    let remaining: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM offline_queue")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(remaining, 0);

    let sent: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM messages WHERE subject = 'Replay me'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(sent, 1);
}

#[tokio::test]
async fn test_outbox_replay_backs_off_on_failure() {
    let state = state_with_scripted_provider(true).await;
    let app = create_router(state.clone());
    let (user_id, _) = register_and_get_token(&app, "replay_fail@kestrel.dev").await;
    let user_uuid = uuid::Uuid::parse_str(&user_id).unwrap();
    let account = seed_account(&state.db, user_uuid, "gmail", "Work Gmail").await;
    seed_queued_send(&state, account.id.0, "Fail me").await;

    let replayed = backend::api::outbox_worker::process_outbox_once(
        &state.db,
        &state.plugin_manager,
        TEST_SECRET,
    )
    .await
    .unwrap();
    assert_eq!(replayed, 0);

    let pool = match &state.db {
        backend::db::pool::DbPool::Sqlite(p) => p.clone(),
        _ => panic!("Expected SQLite pool in test suite"),
    };
    let row: (i32, i64) = sqlx::query_as(
        "SELECT retry_count, next_attempt_at FROM offline_queue WHERE action = 'send-message'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(row.0, 1);
    assert!(row.1 > chrono::Utc::now().timestamp());
}

#[tokio::test]
async fn test_unknown_webhook_provider_returns_404() {
    let state = create_test_state().await;
    let app = create_router(state);

    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/webhooks/not-a-provider")
                .header("content-type", "application/json")
                .body(Body::from("{}"))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

async fn post_json(
    app: &axum::Router,
    uri: &str,
    payload: serde_json::Value,
) -> (StatusCode, serde_json::Value) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(uri)
                .header("content-type", "application/json")
                .body(Body::from(payload.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let json = serde_json::from_slice(&body).unwrap_or(serde_json::Value::Null);
    (status, json)
}

#[tokio::test]
async fn test_duplicate_registration_is_indistinguishable() {
    let app = create_router(create_test_state().await);
    let username = "duplicate_reg@kestrel.dev";

    let (first_status, first_body) = post_json(
        &app,
        "/api/v1/auth/register",
        json!({ "username": username, "password": "Password123!" }),
    )
    .await;
    assert_eq!(first_status, StatusCode::CREATED);

    let (second_status, second_body) = post_json(
        &app,
        "/api/v1/auth/register",
        json!({ "username": username, "password": "OtherPassword456!" }),
    )
    .await;

    assert_eq!(second_status, first_status);
    assert_eq!(
        second_body
            .as_object()
            .map(|b| b.keys().collect::<Vec<_>>()),
        first_body.as_object().map(|b| b.keys().collect::<Vec<_>>())
    );
    assert!(
        !second_body.to_string().to_lowercase().contains("exist"),
        "duplicate registration leaked account existence: {second_body}"
    );

    // The duplicate attempt must not have replaced the original password.
    let (token_status, _) = post_json(
        &app,
        "/api/v1/auth/token",
        json!({ "username": username, "password": "Password123!" }),
    )
    .await;
    assert_eq!(token_status, StatusCode::OK);
}

#[tokio::test]
async fn test_malformed_search_query_is_client_error() {
    let app = create_router(create_test_state().await);
    let (_, token) = register_and_get_token(&app, "search_syntax@kestrel.dev").await;

    for query in ["%22", "notacolumn%3A", "%2A%2A%2A", "hello%20OR"] {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri(format!("/api/v1/search?q={query}"))
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(
            response.status(),
            StatusCode::BAD_REQUEST,
            "malformed query {query} should be a client error"
        );
    }

    let long_query = "a".repeat(257);
    let response = app
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/api/v1/search?q={long_query}"))
                .header("authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn test_calendar_feeds() {
    let state = create_test_state().await;
    let app = create_router(state.clone());
    let (user_id, token) = register_and_get_token(&app, "feed_test@kestrel.dev").await;
    let user_uuid = uuid::Uuid::parse_str(&user_id).unwrap();

    let account = seed_account(&state.db, user_uuid, "google", "Google Calendar").await;
    let cal = seed_calendar(&state.db, account.id.0, "Engineering", true).await;
    let start_ts = chrono::Utc::now().timestamp();
    let end_ts = start_ts + 3600;
    let event = common::seed_event(
        &state.db,
        account.id.0,
        cal.id.0,
        "ext-evt-1",
        start_ts,
        end_ts,
    )
    .await;

    // 1. Create a feed
    let res = app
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

    let status = res.status();
    let body_bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    if status != StatusCode::OK {
        panic!(
            "Status was {status}. Body: {:?}",
            String::from_utf8_lossy(&body_bytes)
        );
    }
    assert_eq!(status, StatusCode::OK);

    let feed_res: serde_json::Value = serde_json::from_slice(&body_bytes).unwrap();

    let url = feed_res["url"].as_str().unwrap().to_string();
    let token_str = feed_res["token"].as_str().unwrap().to_string();

    // 2. Fetch the feed (valid token)
    let path = url.split("localhost").last().unwrap_or(&url); // Get relative path if any
    let relative_url = if url.starts_with("http") {
        let url_obj = url::Url::parse(&url).unwrap();
        format!("{}?{}", url_obj.path(), url_obj.query().unwrap_or(""))
    } else {
        url.clone()
    };

    let res2 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(&relative_url)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    let status2 = res2.status();
    let etag = if let Some(e) = res2.headers().get("ETAG") {
        e.to_str().unwrap().to_string()
    } else {
        "".to_string()
    };
    let ics_bytes = axum::body::to_bytes(res2.into_body(), usize::MAX)
        .await
        .unwrap();
    if status2 != StatusCode::OK {
        panic!(
            "Status was {status2}. Body: {:?}",
            String::from_utf8_lossy(&ics_bytes)
        );
    }
    assert_eq!(status2, StatusCode::OK);

    let ics = String::from_utf8(ics_bytes.to_vec()).unwrap();

    assert!(ics.contains("BEGIN:VCALENDAR"));
    if !ics.contains("BEGIN:VEVENT") {
        panic!("VEVENT not found in ICS. ICS: {}", ics);
    }
    assert!(ics.contains(&event.id.0.to_string()));

    // 3. Fetch the feed with If-None-Match (304 Not Modified)
    let res3 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(&relative_url)
                .header("If-None-Match", etag)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res3.status(), StatusCode::NOT_MODIFIED);

    // 4. Revoke feed
    let res4 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/v1/calendars/{}/feed", cal.id.0))
                .header("authorization", format!("Bearer {}", token))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res4.status(), StatusCode::NO_CONTENT);

    // 5. Fetch revoked feed (404)
    let res5 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(&relative_url)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res5.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn test_event_detail_exposes_and_dismisses_conflict() {
    use backend::core::models::{CalendarEvent, HistoricalRevision};
    use backend::core::repository::{EventRepository, HistoricalRevisionRepository};
    use backend::core::types::DbUuid;
    use backend::db::pool::DbPool;
    use backend::db::sqlite::event_repository::SqliteEventRepository;
    use backend::db::sqlite::revision_repository::SqliteRevisionRepository;

    let state = create_test_state().await;
    let app = create_router(state.clone());
    let (user_id, token) = register_and_get_token(&app, "cal_conflict@kestrel.dev").await;
    let user_uuid = uuid::Uuid::parse_str(&user_id).unwrap();
    let account = seed_account(&state.db, user_uuid, "google", "Work Calendar").await;
    let cal = seed_calendar(&state.db, account.id.0, "Team", true).await;

    let pool = match &state.db {
        DbPool::Sqlite(p) => p.clone(),
        _ => panic!("Expected SQLite pool in test suite"),
    };

    let now = chrono::Utc::now().timestamp();
    let event_id = uuid::Uuid::new_v4();
    let revision_id = uuid::Uuid::new_v4();
    SqliteEventRepository::new(pool.clone())
        .upsert(&CalendarEvent {
            id: DbUuid::from(event_id),
            account_id: account.id,
            calendar_id: cal.id,
            external_id: "ext-conflict-1".to_string(),
            title: "Local Title".to_string(),
            description: None,
            location: None,
            start_time: now,
            end_time: now + 3600,
            is_all_day: false,
            recurrence_rules: None,
            organizer_email: None,
            organizer_name: None,
            attendees: None,
            status: Some("confirmed".to_string()),
            has_conflict: true,
            created_at: now - 100,
            updated_at: now,
        })
        .await
        .unwrap();

    SqliteRevisionRepository::new(pool)
        .create(&HistoricalRevision {
            id: DbUuid::from(revision_id),
            resource_type: "calendar_event".to_string(),
            resource_id: DbUuid::from(event_id),
            serialized_payload: serde_json::json!({
                "title": "Server Title",
            })
            .to_string(),
            revision_number: 1,
            created_at: now,
        })
        .await
        .unwrap();

    // 1. GET /api/v1/events/:id exposes latest "calendar_event" revision conflict
    let get_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/api/v1/events/{}", event_id))
                .header("authorization", format!("Bearer {}", token))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(get_res.status(), StatusCode::OK);
    let body: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(get_res.into_body(), 65536)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(body["conflict"]["revision_id"], revision_id.to_string());

    // 2. Dismiss clears conflict
    let dismiss_res = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/events/{}/conflict/dismiss", event_id))
                .header("authorization", format!("Bearer {}", token))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(dismiss_res.status(), StatusCode::OK);
    let dismissed: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(dismiss_res.into_body(), 65536)
            .await
            .unwrap(),
    )
    .unwrap();
    assert!(dismissed["conflict"].is_null());
}

#[tokio::test]
async fn test_import_ics_uid_upsert_rrule_and_rsvp_attendee() {
    let state = create_test_state().await;
    let app = create_router(state.clone());
    let (user_id, token) = register_and_get_token(&app, "ics_upsert@kestrel.dev").await;
    let user_uuid = uuid::Uuid::parse_str(&user_id).unwrap();
    let account = seed_account(&state.db, user_uuid, "google", "Work Calendar").await;
    let cal = seed_calendar(&state.db, account.id.0, "Team", true).await;

    let ics_v1 = format!(
        concat!(
            "BEGIN:VCALENDAR\r\n",
            "BEGIN:VEVENT\r\n",
            "UID:weekly-sync-k1628@kestrel.dev\r\n",
            "SUMMARY:Weekly Sync v1\r\n",
            "DTSTART:20261102T090000Z\r\n",
            "DTEND:20261102T100000Z\r\n",
            "RRULE:FREQ=WEEKLY;BYDAY=MO\r\n",
            "ATTENDEE;CN=Owner;PARTSTAT=NEEDS-ACTION:mailto:{}\r\n",
            "END:VEVENT\r\n",
            "END:VCALENDAR\r\n",
        ),
        account.provider_account_id
    );

    let res1 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/events/import-ics")
                .header("authorization", format!("Bearer {}", token))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({ "calendar_id": cal.id.0, "ics_body": ics_v1 }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res1.status(), StatusCode::CREATED);
    let created: serde_json::Value =
        serde_json::from_slice(&axum::body::to_bytes(res1.into_body(), 65536).await.unwrap())
            .unwrap();
    let event_id = created["id"].as_str().unwrap().to_string();

    // Re-import with same UID updates in place (200 OK, same ID)
    let ics_v2 = ics_v1.replace("Weekly Sync v1", "Weekly Sync v2");
    let res2 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/events/import-ics")
                .header("authorization", format!("Bearer {}", token))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({ "calendar_id": cal.id.0, "ics_body": ics_v2 }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res2.status(), StatusCode::OK);
    let updated: serde_json::Value =
        serde_json::from_slice(&axum::body::to_bytes(res2.into_body(), 65536).await.unwrap())
            .unwrap();
    assert_eq!(updated["id"], event_id);
    assert_eq!(updated["title"], "Weekly Sync v2");

    // RSVP updates both event status and matching attendee PARTSTAT
    let rsvp_res = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/events/{}/rsvp", event_id))
                .header("authorization", format!("Bearer {}", token))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({ "status": "accepted" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(rsvp_res.status(), StatusCode::OK);
    let detail: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(rsvp_res.into_body(), 65536)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(detail["recurrence_rules"], "FREQ=WEEKLY;BYDAY=MO");
    assert_eq!(detail["status"], "accepted");
    let attendees: serde_json::Value =
        serde_json::from_str(detail["attendees"].as_str().unwrap()).unwrap();
    assert_eq!(attendees[0]["status"], "accepted");
}
