use chrono::TimeZone;
use serde_json::{Map, Value};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedVevent {
    pub uid: Option<String>,
    pub title: String,
    pub description: Option<String>,
    pub location: Option<String>,
    pub start_time: Option<i64>,
    pub end_time: Option<i64>,
    pub is_all_day: bool,
    pub rrule: Option<String>,
    pub status: Option<String>,
    pub organizer_name: Option<String>,
    pub organizer_email: Option<String>,
    pub attendees: Vec<Value>,
}

pub fn unfold_ics_lines(ics_body: &str) -> String {
    let mut unfolded = String::with_capacity(ics_body.len());
    let mut current_line = String::new();
    for raw in ics_body.lines() {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if let Some(cont) = line.strip_prefix(' ').or_else(|| line.strip_prefix('\t')) {
            current_line.push_str(cont);
            continue;
        }
        if !current_line.is_empty() {
            unfolded.push_str(&current_line);
            unfolded.push('\n');
        }
        current_line = line.to_string();
    }
    if !current_line.is_empty() {
        unfolded.push_str(&current_line);
        unfolded.push('\n');
    }
    unfolded
}

pub fn unescape_ics(s: &str) -> String {
    let mut res = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(&nc) = chars.peek() {
                match nc {
                    '\\' | ';' | ',' => {
                        res.push(nc);
                        chars.next();
                    }
                    'n' | 'N' => {
                        res.push('\n');
                        chars.next();
                    }
                    _ => res.push('\\'),
                }
            } else {
                res.push('\\');
            }
        } else {
            res.push(c);
        }
    }
    res
}

pub fn escape_ics(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace(';', "\\;")
        .replace(',', "\\,")
        .replace('\n', "\\n")
        .replace('\r', "")
}

pub fn parse_ics_datetime(s: &str) -> Option<(i64, bool)> {
    let trimmed = s.trim();
    if trimmed.len() == 8 {
        let year = trimmed[0..4].parse::<i32>().ok()?;
        let month = trimmed[4..6].parse::<u32>().ok()?;
        let day = trimmed[6..8].parse::<u32>().ok()?;
        let dt = chrono::Utc
            .with_ymd_and_hms(year, month, day, 0, 0, 0)
            .single()?;
        return Some((dt.timestamp(), true));
    }

    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(trimmed) {
        return Some((dt.with_timezone(&chrono::Utc).timestamp(), false));
    }

    if trimmed.len() == 16 && trimmed.ends_with('Z') {
        let year = trimmed[0..4].parse::<i32>().ok()?;
        let month = trimmed[4..6].parse::<u32>().ok()?;
        let day = trimmed[6..8].parse::<u32>().ok()?;
        let hour = trimmed[9..11].parse::<u32>().ok()?;
        let minute = trimmed[11..13].parse::<u32>().ok()?;
        let second = trimmed[13..15].parse::<u32>().ok()?;
        let dt = chrono::Utc
            .with_ymd_and_hms(year, month, day, hour, minute, second)
            .single()?;
        return Some((dt.timestamp(), false));
    }

    None
}

pub fn format_ics_datetime(ts: i64, is_all_day: bool) -> String {
    let dt = chrono::Utc
        .timestamp_opt(ts, 0)
        .single()
        .unwrap_or(chrono::DateTime::UNIX_EPOCH);
    if is_all_day {
        dt.format("%Y%m%d").to_string()
    } else {
        dt.format("%Y%m%dT%H%M%SZ").to_string()
    }
}

fn strip_mailto(value: &str) -> String {
    value
        .strip_prefix("mailto:")
        .or_else(|| value.strip_prefix("MAILTO:"))
        .unwrap_or(value)
        .trim()
        .to_string()
}

fn parse_param(key_with_params: &str, target_param: &str) -> Option<String> {
    let (_, params_str) = key_with_params.split_once(';')?;
    for param in params_str.split(';') {
        if let Some((pk, pv)) = param.split_once('=')
            && pk.eq_ignore_ascii_case(target_param)
        {
            return Some(pv.trim_matches('"').to_string());
        }
    }
    None
}

fn parse_attendee(key_with_params: &str, value: &str) -> Value {
    let mut map = Map::new();
    map.insert("email".to_string(), Value::String(strip_mailto(value)));
    if let Some(name) = parse_param(key_with_params, "CN") {
        map.insert("name".to_string(), Value::String(name));
    }
    if let Some(partstat) = parse_param(key_with_params, "PARTSTAT") {
        let status = match partstat.to_uppercase().as_str() {
            "ACCEPTED" => "accepted",
            "DECLINED" => "declined",
            "TENTATIVE" => "tentative",
            _ => "needsAction",
        };
        map.insert("status".to_string(), Value::String(status.to_string()));
    }
    Value::Object(map)
}

fn apply_vevent_field(event: &mut ParsedVevent, key: &str, value: &str) {
    let key_upper = key.to_uppercase();
    let prop_name = key_upper.split(';').next().unwrap_or("");
    match prop_name {
        "UID" => {
            let uid = unescape_ics(value).trim().to_string();
            if !uid.is_empty() {
                event.uid = Some(uid);
            }
        }
        "SUMMARY" => event.title = unescape_ics(value),
        "DESCRIPTION" => event.description = Some(unescape_ics(value)),
        "LOCATION" => event.location = Some(unescape_ics(value)),
        "STATUS" => event.status = Some(unescape_ics(value)),
        "RRULE" => {
            let rule = value.trim().to_string();
            if !rule.is_empty() {
                event.rrule = Some(rule);
            }
        }
        "DTSTART" => {
            if let Some((ts, all_day)) = parse_ics_datetime(value) {
                event.start_time = Some(ts);
                event.is_all_day = event.is_all_day || all_day;
            }
        }
        "DTEND" => {
            if let Some((ts, all_day)) = parse_ics_datetime(value) {
                event.end_time = Some(ts);
                event.is_all_day = event.is_all_day || all_day;
            }
        }
        "ORGANIZER" => {
            event.organizer_email = Some(strip_mailto(value));
            event.organizer_name = parse_param(key, "CN");
        }
        "ATTENDEE" => event.attendees.push(parse_attendee(key, value)),
        _ => {}
    }
}

pub fn parse_vevent(ics_body: &str) -> Option<ParsedVevent> {
    let unfolded = unfold_ics_lines(ics_body);
    let mut event = ParsedVevent::default();
    let mut in_vevent = false;
    let mut found = false;

    for line in unfolded.lines() {
        if line == "BEGIN:VEVENT" {
            in_vevent = true;
            found = true;
            continue;
        }
        if line == "END:VEVENT" {
            break;
        }
        if in_vevent && let Some((k, v)) = line.split_once(':') {
            apply_vevent_field(&mut event, k, v);
        }
    }

    found.then_some(event)
}

/// Update the matching attendee's `status` field (case-insensitive email match)
/// inside a serialized JSON attendee array.
pub fn update_attendee_rsvp_status(
    attendees_json: Option<&str>,
    account_email: &str,
    status: &str,
) -> Option<String> {
    let raw = attendees_json?;
    let mut attendees: Vec<Value> = serde_json::from_str(raw).ok()?;
    let target = account_email.trim().to_lowercase();
    let mut changed = false;

    for entry in &mut attendees {
        if let Some(obj) = entry.as_object_mut()
            && obj
                .get("email")
                .and_then(Value::as_str)
                .is_some_and(|e| e.trim().eq_ignore_ascii_case(&target))
        {
            obj.insert("status".to_string(), Value::String(status.to_string()));
            changed = true;
        }
    }

    if !changed {
        return Some(raw.to_string());
    }

    serde_json::to_string(&attendees).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_unescape_ics() {
        assert_eq!(unescape_ics("Line1\\nLine2"), "Line1\nLine2");
        assert_eq!(unescape_ics("Comma\\,\\;slash\\\\"), "Comma,;slash\\");
        assert_eq!(unescape_ics("Hello World"), "Hello World");
    }

    #[test]
    fn test_escape_ics() {
        assert_eq!(escape_ics("Hello World"), "Hello World");
        assert_eq!(escape_ics("Line 1\nLine 2"), "Line 1\\nLine 2");
        assert_eq!(escape_ics("Comma,;slash\\"), "Comma\\,\\;slash\\\\");
    }

    #[test]
    fn test_parse_ics_datetime() {
        assert_eq!(
            parse_ics_datetime("20231028T143045Z"),
            Some((1698503445, false))
        );
        assert_eq!(parse_ics_datetime("20231028"), Some((1698451200, true)));
        assert_eq!(parse_ics_datetime("InvalidString"), None);
    }

    #[test]
    fn test_format_ics_datetime() {
        let ts = chrono::Utc
            .with_ymd_and_hms(2023, 10, 28, 14, 30, 45)
            .unwrap()
            .timestamp();
        assert_eq!(format_ics_datetime(ts, false), "20231028T143045Z");
        assert_eq!(format_ics_datetime(ts, true), "20231028");
        assert_eq!(format_ics_datetime(i64::MAX, false), "19700101T000000Z");
        assert_eq!(format_ics_datetime(i64::MIN, true), "19700101");
    }

    #[test]
    fn test_parse_vevent_extracts_uid_rrule_and_attendees() {
        let ics = concat!(
            "BEGIN:VCALENDAR\r\n",
            "BEGIN:VEVENT\r\n",
            "UID:weekly-sync-42@kestrel.dev\r\n",
            "SUMMARY:Weekly Sync\r\n",
            "DESCRIPTION:Line 1\r\n",
            " continued\r\n",
            "DTSTART:20261102T090000Z\r\n",
            "DTEND:20261102T100000Z\r\n",
            "RRULE:FREQ=WEEKLY;BYDAY=MO\r\n",
            "ORGANIZER;CN=\"Alice\":mailto:alice@kestrel.dev\r\n",
            "ATTENDEE;CN=Bob;PARTSTAT=NEEDS-ACTION:mailto:bob@kestrel.dev\r\n",
            "END:VEVENT\r\n",
            "END:VCALENDAR\r\n",
        );

        let parsed = parse_vevent(ics).unwrap();
        assert_eq!(parsed.uid.as_deref(), Some("weekly-sync-42@kestrel.dev"));
        assert_eq!(parsed.title, "Weekly Sync");
        assert_eq!(parsed.description.as_deref(), Some("Line 1continued"));
        assert_eq!(parsed.rrule.as_deref(), Some("FREQ=WEEKLY;BYDAY=MO"));
        assert_eq!(parsed.organizer_name.as_deref(), Some("Alice"));
        assert_eq!(parsed.organizer_email.as_deref(), Some("alice@kestrel.dev"));
        assert_eq!(parsed.attendees.len(), 1);
        assert_eq!(parsed.attendees[0]["status"], "needsAction");
    }

    #[test]
    fn test_update_attendee_rsvp_status_matches_case_insensitively() {
        let json = r#"[{"email":"Alice@Example.com","name":"Alice","status":"needsAction"},{"email":"bob@example.com","status":"accepted"}]"#;
        let updated = update_attendee_rsvp_status(Some(json), "alice@example.com", "declined")
            .expect("should return updated json");
        let parsed: Vec<Value> = serde_json::from_str(&updated).unwrap();
        assert_eq!(parsed[0]["status"], "declined");
        assert_eq!(parsed[1]["status"], "accepted");
    }
}
