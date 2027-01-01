import { describe, expect, it } from 'vitest';
import { mapApiEventToUi, resolveBackendEventId, type EventUiFields } from './eventDetail';

describe('eventDetail helpers', () => {
  it('maps snake_case backend EventDetail into camelCase UI state without leaking snake_case keys', () => {
    const current: EventUiFields = {
      id: 'evt-1:1700000000',
      eventId: 'evt-1',
      title: 'Old Title',
      date: '2026-01-01',
      startTime: '09:00',
      endTime: '10:00',
      color: '#3b82f6',
      hasConflict: true,
      conflict: { revision_id: 'rev-1' },
    };

    const start = Math.floor(Date.UTC(2026, 5, 15, 14, 0, 0) / 1000);
    const end = start + 3600;
    const mapped = mapApiEventToUi(
      {
        id: 'evt-1',
        title: 'Restored Title',
        description: 'Updated description',
        location: 'Room A',
        start_time: start,
        end_time: end,
        is_all_day: false,
        calendar_id: 'cal-2',
        organizer_name: 'Alice',
        attendees: JSON.stringify([{ email: 'bob@example.com', status: 'accepted' }]),
        status: 'confirmed',
        recurrence_rules: 'FREQ=WEEKLY',
        conflict: null,
      },
      current,
    );

    expect(mapped.id).toBe('evt-1:1700000000');
    expect(mapped.eventId).toBe('evt-1');
    expect(mapped.title).toBe('Restored Title');
    expect(mapped.description).toBe('Updated description');
    expect(mapped.location).toBe('Room A');
    expect(mapped.date).toBe('2026-06-15');
    expect(mapped.calendarId).toBe('cal-2');
    expect(mapped.organizer).toBe('Alice');
    expect(mapped.attendees).toEqual([{ email: 'bob@example.com', status: 'accepted' }]);
    expect(mapped.status).toBe('confirmed');
    expect(mapped.rrule).toBe('FREQ=WEEKLY');
    expect(mapped.hasConflict).toBe(false);
    expect(mapped.conflict).toBeNull();
    expect('start_time' in mapped).toBe(false);
    expect('end_time' in mapped).toBe(false);
  });

  it('prefers eventId over occurrence id', () => {
    expect(resolveBackendEventId({ id: 'uuid-1:1700', eventId: 'uuid-1' })).toBe('uuid-1');
    expect(resolveBackendEventId({ id: 'uuid-2' })).toBe('uuid-2');
    expect(resolveBackendEventId(null)).toBeUndefined();
  });
});
