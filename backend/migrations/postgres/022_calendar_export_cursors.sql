CREATE TABLE IF NOT EXISTS calendar_export_cursors (
    account_id UUID NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    calendar_id UUID NOT NULL REFERENCES calendars(id) ON DELETE CASCADE,
    cursor TEXT NOT NULL,
    updated_at BIGINT NOT NULL,
    PRIMARY KEY (account_id, calendar_id)
);
