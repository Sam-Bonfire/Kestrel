export interface EventConflictInfo {
  revision_id: string;
  revision_number?: number;
  created_at?: number | null;
}

export interface ApiEventDetail {
  id: string;
  title?: string;
  description?: string | null;
  location?: string | null;
  start_time: number;
  end_time: number;
  is_all_day?: boolean;
  calendar_id?: string;
  organizer_name?: string | null;
  organizer_email?: string | null;
  attendees?: string | null;
  status?: string | null;
  rrule?: string | null;
  recurrence_rules?: string | null;
  has_conflict?: boolean;
  conflict?: EventConflictInfo | null;
}

export interface EventUiFields {
  id?: string;
  eventId?: string;
  title: string;
  date: string;
  startTime: string;
  endTime: string;
  description?: string;
  color: string;
  location?: string;
  category?: string;
  organizer?: string;
  priority?: string;
  status?: string;
  attendees?: {
    name?: string;
    email: string;
    status?: 'accepted' | 'declined' | 'tentative' | 'needsAction';
    rsvp?: 'yes' | 'no' | 'maybe';
  }[];
  rsvpStatus?: 'yes' | 'no' | 'maybe' | 'none';
  isAllDay?: boolean;
  calendarId?: string;
  rrule?: string;
  hasConflict?: boolean;
  conflict?: EventConflictInfo | null;
}

function parseAttendees(raw: string | null | undefined): EventUiFields['attendees'] {
  if (!raw) return [];
  try {
    const parsed: unknown = JSON.parse(raw);
    return Array.isArray(parsed) ? (parsed as EventUiFields['attendees']) : [];
  } catch {
    return [];
  }
}

function formatClock(unixSeconds: number): string {
  return new Date(unixSeconds * 1000).toLocaleTimeString('en-GB', {
    hour: '2-digit',
    minute: '2-digit',
  });
}

/**
 * Merge a snake_case backend EventDetail response into camelCase UI fields
 * without leaking raw API keys onto the UI event object.
 */
export function mapApiEventToUi(detail: ApiEventDetail, current: EventUiFields): EventUiFields {
  return {
    ...current,
    eventId: detail.id,
    title: detail.title ?? current.title,
    description: detail.description ?? '',
    location: detail.location ?? '',
    date: new Date(detail.start_time * 1000).toISOString().split('T')[0],
    startTime: formatClock(detail.start_time),
    endTime: formatClock(detail.end_time),
    isAllDay: detail.is_all_day ?? current.isAllDay,
    calendarId: detail.calendar_id ?? current.calendarId,
    organizer: detail.organizer_name ?? detail.organizer_email ?? current.organizer,
    attendees: detail.attendees !== undefined ? parseAttendees(detail.attendees) : current.attendees,
    status: detail.status ?? current.status,
    rrule: detail.recurrence_rules ?? detail.rrule ?? current.rrule,
    hasConflict: Boolean(detail.conflict ?? detail.has_conflict),
    conflict: detail.conflict ?? null,
  };
}

export function resolveBackendEventId(event: Pick<EventUiFields, 'id' | 'eventId'> | null | undefined): string | undefined {
  if (!event) return undefined;
  return event.eventId || event.id;
}
