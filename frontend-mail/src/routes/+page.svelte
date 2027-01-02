<script lang="ts">
  import Sidebar from '$lib/components/Sidebar.svelte';
  import TabStrip from '$lib/components/tabs/TabStrip.svelte';
  import { tabsStore } from '$lib/stores/tabsStore.svelte.js';
  import { profilesStore } from '$lib/stores/profilesStore.svelte.js';
  import ThreadList from '$lib/components/ThreadList.svelte';
  import ScreenerQueue from '$lib/components/ScreenerQueue.svelte';
  import ClipsLibrary from '$lib/components/ClipsLibrary.svelte';
  import { firstTimeSenders, approveSender, loadScreened } from '@kestrel/shared';
  import CenterPeek from '$lib/components/CenterPeek.svelte';
  import ComposeModal from '$lib/components/ComposeModal.svelte';
  import CommandPalette from '$lib/components/CommandPalette.svelte';
  import MailSettingsModal from '$lib/components/MailSettingsModal.svelte';
  import { SettingsModal } from '@kestrel/shared';
  import { AppShell, ReauthBanner, UndoToast, Breadcrumbs, SyncErrorBanner } from '@kestrel/shared/components';
  import { registerShortcuts, authState, initAuth, logout, addRevokedAccount, triggerUndoAction, relativeTimeTick, mailSnoozeDefault, setCurrentCrumb, focusMode, exitFocusMode } from '@kestrel/shared/stores';
  import { formatRelativeTime, formatExactDateTime, resolveSnoozeTimestamp, snoozePresetLabel, type SnoozePreset } from '@kestrel/shared';
  import { isNewsletter, setUnreadBadge, resolveBucket, type PinMap, type Bucket } from '@kestrel/shared';
  import { categorizeEmail, type EmailCategory } from '@kestrel/shared';
  import { triageCandidates, shouldRunTriage, markTriageRun, smartTriageEnabled } from '@kestrel/shared';
  import { get } from 'svelte/store';
  import { replayOfflineQueue, searchMessages, getRawEmlBlob } from '@kestrel/shared/api';
  import { popoutDraftNonce, takePopoutDraft, openComposePopout } from '@kestrel/shared';
  import { enqueueOutboxItem, getOutboxItems, updateOutboxItem, removeOutboxItem } from '@kestrel/shared/offline';
  import { registerNotificationCategories, sendMailNotification } from '$lib/notifications';
  import { mailStore } from '$lib/stores/mailStore.svelte.js';
  import { getCustomViews, saveCustomView, deleteCustomView, updateCustomView } from '$lib/utils/customViews';
  import { inboxCategory } from '$lib/utils/inboxCategory';
  import { onMount, untrack, onDestroy } from 'svelte';
  import { setPomodoroCompleteHandler } from '@kestrel/shared/stores';

  function announcePomodoroPhase(phase: string) {
    const body = phase === 'work' ? 'Focus session complete — time for a break.' : 'Break over — back to focus.';
    if ((window as any).__TAURI_INTERNALS__) {
      void sendMailNotification({ title: 'Pomodoro', body });
    } else {
      console.info('[Pomodoro]', body);
    }
  }
  import { buildDailyBriefing, shouldShowBriefing, markBriefingShown } from '@kestrel/shared';

  // Morning briefing: unread digest, once per day after inbox loads.
  let briefingDone = $state(false);
  $effect(() => {
    if (!briefingDone && authState.isAuthenticated && !isLoading) {
      briefingDone = true;
      deliverMailBriefing();
    }
  });
  function deliverMailBriefing() {
    if (!shouldShowBriefing()) return;
    const unread = allEmails.filter((e) => e.isUnread && !e.isTrash && !e.isSpam).length;
    const briefing = buildDailyBriefing({ events: [], unreadCount: unread });
    markBriefingShown();
    if ((window as any).__TAURI_INTERNALS__) {
      void sendMailNotification({ title: briefing.title, body: briefing.body });
    } else {
      console.info('[Briefing]', briefing.title, briefing.body);
    }
  }

  async function replayOutbox() {
    if (!navigator.onLine) return;

    const outbox = getOutboxItems();

    // Calculate exponential backoff times
    const now = Date.now();
    const pending = outbox.filter(item => {
      if (item.status === 'pending' || item.status === 'sending') return true;
      if (item.status === 'failed' && item.retry_count < 5) {
        // Backoff: 5s, 15s, 45s, 135s... (5 * 3^retry_count)
        const delayMs = 5000 * Math.pow(3, item.retry_count - 1);
        const lastAttempt = new Date(item.created_at).getTime(); // Note: we'd ideally track last_attempt_at but created_at will suffice for a simple delay
        return (now - lastAttempt) > delayMs;
      }
      return false;
    });

    for (const item of pending) {
      updateOutboxItem(item.id, { status: 'sending' });
      // Find matching email in state
      allEmails = allEmails.map(e => e.id === item.id ? { ...e, outboxStatus: 'sending' } : e);

      try {
        const api = await import('@kestrel/shared/api');
        await api.sendMessage({ account_id: activeAccountId || '1', to: [item.to], subject: item.subject, body_text: item.body_html || item.body_text || '' } as any);

        removeOutboxItem(item.id);
        allEmails = allEmails.filter(e => e.id !== item.id);
      } catch (err) {
        const nextRetry = item.retry_count + 1;
        const newStatus = nextRetry >= 5 ? 'failed' : 'pending';
        updateOutboxItem(item.id, {
          status: newStatus,
          retry_count: nextRetry,
          last_error: err instanceof Error ? err.message : String(err),
        });
        allEmails = allEmails.map(e => e.id === item.id ? { ...e, outboxStatus: newStatus } : e);
      }
    }
  }

  let interval: ReturnType<typeof setInterval>;

  onMount(() => {
    // Initial offline queue replay
    replayOfflineQueue().catch(console.error);
    replayOutbox();
    
    // Setup online listener
    const onOnline = () => {
      replayOfflineQueue().catch(console.error);
      replayOutbox();
    };
    window.addEventListener('online', onOnline);

    // Implement exponential backoff conceptually. We'll poll every 5 seconds,
    // but the filter logic limits it based on retry count manually in the real app.
    // For now, poll more frequently to allow the 'retry_count' logic in replayOutbox to take effect
    interval = setInterval(() => {
      if (navigator.onLine) replayOutbox();
    }, 5000); // Check every 5 seconds

    // Register interactive notification category (Reply / Mark as Read / Archive)
    registerNotificationCategories().catch(console.error);

    if (typeof window !== 'undefined' && (window as any).__TAURI_INTERNALS__) {
      import('@tauri-apps/plugin-notification').then(({ onAction }) => {
        onAction(async (event: any) => {
          const messageId = event.notification?.id;
          try {
            if (event.actionId === 'mark_read' && messageId) {
              const api = await import('@kestrel/shared/api');
              await api.markAsRead(messageId);
              allEmails = allEmails.map(e => e.id === messageId ? { ...e, isUnread: false } : e);
            } else if (event.actionId === 'archive' && messageId) {
              const api = await import('@kestrel/shared/api');
              await api.archiveMessage(messageId);
              allEmails = allEmails.map(e => e.id === messageId ? { ...e, isArchived: true } : e);
            } else if (event.actionId === 'reply' && event.inputValue) {
              const api = await import('@kestrel/shared/api');
              await api.sendMessage({ account_id: '1', to: [event.notification?.body?.split('\n')[0] || 'unknown'], subject: 'Re: Message', body_text: event.inputValue } as any);
            }
          } catch (err) {
            console.error('Notification action failed:', err);
          }
        }).catch(err => console.warn("Notification action listener error:", err));
      }).catch(() => {});
    }
    
    return () => {
      window.removeEventListener('online', onOnline);
    };
  });

  // ── Accounts ────────────────────────────────────────────────────
  // Defaults double as the offline fallback; replaced by the account
  // store once authenticated (K-1475).
  let accounts = $state([
    { id: '1', name: 'Personal Gmail',  email: 'alex@gmail.com',   color: '#EA4335', provider: 'gmail' },
    { id: '2', name: 'Work Outlook',    email: 'alex@kestrel.dev', color: '#0078D4', provider: 'outlook' },
  ]);
  let accountsLoaded = $state(false);
  let activeAccountId = $state('all');

  // Effective message scope: an explicit account pick wins; otherwise the
  // active profile's account list ('all' = everything). Counts, screener,
  // unscreened keys and hidden-for-review all read this single derived value.
  let scopedAccountIds = $derived.by(() => {
    if (activeAccountId !== 'all') return [activeAccountId];
    if (!profilesStore.loaded) return ['all'];
    const scope = profilesStore.getActiveProfile().scope;
    return scope.kind === 'all' ? ['all'] : scope.accountIds;
  });

  function toSidebarAccount(a: { id: string; provider: string; provider_account_id: string; display_name: string }) {
    const color = a.provider === 'gmail' ? '#EA4335' : a.provider === 'outlook' ? '#0078D4' : '#6B7280';
    return { id: a.id, name: a.display_name, email: a.provider_account_id, color, provider: a.provider };
  }

  $effect(() => {
    if (authState.isAuthenticated && !accountsLoaded) {
      accountsLoaded = true;
      import('@kestrel/shared/api').then(({ listAccounts }) => {
        listAccounts()
          .then((list) => {
            if (list.length > 0) accounts = list.map(toSidebarAccount);
          })
          .catch(() => {
            /* offline or unreachable — defaults stay */
          });
      });
      loadClips();
      loadThreadNotes();
      loadSubjectOverrides();
    }
  });

  // ── App state ───────────────────────────────────────────────────
  let currentView      = $state('inbox');

  // Lifted list filters (bound into ThreadList) + saved custom views.
  let filterCategory = $state<'All' | 'Primary' | 'Updates' | 'Social' | 'Forums'>('All');
  let filterLabel = $state('All');
  let filterAttachmentsOnly = $state(false);
  let filterDateRange = $state<'All' | 'Today' | 'This Week' | 'This Month'>('All');
  let customViews = $state(getCustomViews());
  let activeCustomViewId = $state<string | null>(null);

  function applyCustomView(id: string) {
    const view = customViews.find((v) => v.id === id);
    if (!view) return;
    if (isBatchMode) exitBatch(false);
    currentView = view.filter.view;
    filterCategory = view.filter.category;
    filterLabel = view.filter.label;
    filterAttachmentsOnly = view.filter.attachmentOnly;
    filterDateRange = view.filter.dateRange;
    mailStore.setUnreadFilter(view.filter.unreadOnly);
    tabsStore.updateActiveTab({ threadId: null });
    activeCustomViewId = id;
    isMobileSidebarOpen = false;
  }

  function saveCurrentView(name: string) {
    customViews = saveCustomView(name, {
      view: currentView,
      category: filterCategory,
      label: filterLabel,
      attachmentOnly: filterAttachmentsOnly,
      dateRange: filterDateRange,
      unreadOnly: mailStore.unreadFilterOnly,
    });
    activeCustomViewId = customViews[customViews.length - 1]?.id ?? null;
  }

  function removeCustomView(id: string) {
    customViews = deleteCustomView(id);
    if (activeCustomViewId === id) activeCustomViewId = null;
  }

  function editCustomView(id: string, patch: { name?: string; icon?: string }) {
    customViews = updateCustomView(id, patch);
  }

  // ── Location breadcrumb ──────────────────────────────────────────
  // $effect (not per-handler updates): currentView also changes from keyboard
  // shortcuts, so a single effect covers every change site. The bar mirrors
  // the current view only — no history, so it can never go stale.
  $effect(() => {
    setCurrentCrumb(currentView);
  });

  // Split-pane reader: docked panel keeps the list visible.
  let readerDocked = $state(
    typeof localStorage !== 'undefined' && localStorage.getItem('kestrel:mail:reader_docked') === 'true'
  );
  $effect(() => {
    try {
      localStorage.setItem('kestrel:mail:reader_docked', String(readerDocked));
    } catch {
      // Non-fatal
    }
  });
  let searchQuery      = $state('');
  let selectedThreadId = $state<string | null>(null);
  let previousSelectedThreadId = $state<string | null>(null);

  function updateActiveTabForNavigation(update: Partial<{ view: string; threadId: string | null; searchQuery: string }>) {
    if (tabsStore.loaded) {
      tabsStore.updateActiveTab(update);
    }
  }

  // Tabs mirror page state. Switching tabs reapplies that tab's snapshot;
  // every other flow is page -> tab: handlers set page state directly and
  // this effect reconciles it into the active tab (K-1629).
  let lastAppliedTabId = $state<string | null>(null);
  $effect(() => {
    if (!tabsStore.loaded) return;
    const tab = tabsStore.tabs.find((t) => t.id === tabsStore.activeTabId);
    if (!tab) return;
    if (lastAppliedTabId !== tab.id) {
      lastAppliedTabId = tab.id;
      currentView = tab.view;
      searchQuery = tab.searchQuery || '';
      selectedThreadId = tab.threadId || null;
      return;
    }
    const sameState =
      tab.view === currentView &&
      (tab.searchQuery || '') === searchQuery &&
      (tab.threadId || null) === (selectedThreadId ?? null);
    if (!sameState) {
      tabsStore.updateActiveTab({ view: currentView, searchQuery, threadId: selectedThreadId });
    }
  });
  let isComposeOpen    = $state(false);
  let composeInitialTo = $state<string[]>([]);
  let composeInitialSubject = $state('');
  let composeInitialBody = $state('');
  let composeInitialAttachments = $state<{ filename: string; content_type: string; base64_content: string; size: number }[]>([]);
  let isCommandOpen    = $state(false);
  let isSettingsOpen   = $state(false);
  let isMailSettingsOpen = $state(false);

  let isMobileSidebarOpen = $state(false);
  let initialReplyMode = $state<'reply'|'reply_all'|'forward'|null>(null);
  let isBatchMode = $state(false);
  let batchQueue = $state<string[]>([]);
  let batchIndex = $state(0);
  // Exact view to restore when Focus mode exits.
  let batchReturn = $state<{
    view: string;
    customViewId: string | null;
    category: string;
    label: string;
    attachmentsOnly: boolean;
    dateRange: string;
    selectedId: string | null;
  } | null>(null);

  function advanceBatch(step: 1 | -1) {
    const next = batchIndex + step;
    if (next < 0 || next >= batchQueue.length) return;
    batchIndex = next;
    selectedThreadId = batchQueue[batchIndex]; updateActiveTabForNavigation({ threadId: selectedThreadId });
  }

  function exitBatch(restore = true) {
    isBatchMode = false;
    exitFocusMode();
    if (restore && batchReturn) {
      currentView = batchReturn.view;
      activeCustomViewId = batchReturn.customViewId;
      filterCategory = batchReturn.category as typeof filterCategory;
      filterLabel = batchReturn.label;
      filterAttachmentsOnly = batchReturn.attachmentsOnly;
      filterDateRange = batchReturn.dateRange as typeof filterDateRange;
      selectedThreadId = batchReturn.selectedId;
    } else if (!restore) {
      tabsStore.updateActiveTab({ threadId: null });
    }
    batchReturn = null;
  }

  // Mid-batch the queue item can vanish (archive/delete in the pile).
  // Drop it and carry on instead of stranding an empty reader.
  $effect(() => {
    if (isBatchMode && !isLoading && allEmails.length > 0 && selectedThreadId && !activeEmail) {
      batchQueue = batchQueue.filter((id) => id !== selectedThreadId);
      if (batchQueue.length === 0) {
        exitBatch();
      } else {
        batchIndex = Math.min(batchIndex, batchQueue.length - 1);
        selectedThreadId = batchQueue[batchIndex]; updateActiveTabForNavigation({ threadId: selectedThreadId });
      }
    }
  });

  // Custom labels created dynamically by user
  let customLabels = $state<string[]>([]);

  // ── Real emails from API ───────────────────────────────
  let allEmails = $state<any[]>([]);
  let searchResults = $state<any[] | null>(null);
  let isLoading = $state(true);

  // Single choke point for split-inbox categorization (backend sends no category).
  function classifyEmail(raw: any): EmailCategory {
    let labels: string[] = [];
    try {
      labels = Array.isArray(raw.labels) ? raw.labels : raw.labels ? JSON.parse(raw.labels) : [];
    } catch {
      labels = [];
    }
    return categorizeEmail({
      senderEmail: raw.sender_email ?? raw.senderEmail ?? '',
      subject: raw.subject ?? '',
      snippet: raw.snippet ?? raw.body ?? '',
      labels,
    });
  }

  $effect(() => {
    if (authState.isInitialized && !authState.isAuthenticated) {
      import('$app/navigation').then(({ goto }) => goto('/login'));
      return;
    }
    if (authState.isAuthenticated) {
      import('@kestrel/shared/api').then(({ getMessages, createSyncStream }) => {
        // Initial fetch
        getMessages().then(res => {
          allEmails = res.messages.map((m: any, index: number) => ({
            id: m.id,
            accountId: (m.sender_email?.includes('kestrel') || m.recipients?.includes('kestrel') || m.subject?.includes('Vercel') || index % 3 === 0) ? '2' : '1',
            accountUuid: m.account_id,
            threadId: m.thread_id,
            sender: m.sender_name || m.sender_email,
            senderEmail: m.sender_email,
            to: 'me',
            subject: m.subject || '(no subject)',
            body: m.snippet || '', 
            timestamp: new Date(m.date_received * 1000).toISOString(),
            isUnread: !m.is_read,
            isStarred: (m.labels ? JSON.parse(m.labels) : []).includes('STARRED'),
            isArchived: m.is_archived,
            isSetAside: !!m.is_set_aside,
            isTrash: false,
            isDraft: false,
            isSpam: false,
            hasAttachment: m.has_attachments,
            labels: m.labels ? JSON.parse(m.labels) : [],
            category: classifyEmail(m)
          }));
          isLoading = false;
        }).catch(err => {
          console.error('Failed to load messages:', err);
          if (err?.status === 401 || err?.message?.includes('401') || err?.message?.includes('Unauthorized')) {
            logout();
          }
          isLoading = false;
        });

        // Set up SSE sync listener (Task 34)
        const eventSource = createSyncStream(authState.token ?? undefined);
        eventSource.onmessage = (event) => {
          try {
            const data = JSON.parse(event.data);
            if (data.event_type === 'auth_revocation') {
              if (data.account_id && data.provider) {
                addRevokedAccount(data.account_id, data.provider);
              }
            } else if (data.type === 'new_mail' || data.type === 'sync_complete') {
              console.log('SSE Sync event received, refreshing messages...');
              // Just refetch the list for now
              getMessages().then(res => {
                allEmails = res.messages.map((m: any, index: number) => ({
                  id: m.id,
                  accountId: (m.sender_email?.includes('kestrel') || m.recipients?.includes('kestrel') || m.subject?.includes('Vercel') || index % 3 === 0) ? '2' : '1',
                  accountUuid: m.account_id,
                  threadId: m.thread_id,
                  sender: m.sender_name || m.sender_email,
                  senderEmail: m.sender_email,
                  to: 'me',
                  subject: m.subject || '(no subject)',
                  body: m.snippet || '', 
                  timestamp: new Date(m.date_received * 1000).toISOString(),
            isUnread: !m.is_read,
            isStarred: (m.labels ? JSON.parse(m.labels) : []).includes('STARRED'),
            isArchived: m.is_archived,
            isSetAside: !!m.is_set_aside,
            isTrash: false,
            isDraft: false,
            isSpam: false,
              hasAttachment: m.has_attachments,
              labels: m.labels ? JSON.parse(m.labels) : [],
              category: classifyEmail(m)
            }));
          });
              
              // Trigger Tauri native notification (Task 35)
              if (data.type === 'new_mail') {
                void sendMailNotification({
                  title: 'New Email Received',
                  body: data.subject || 'You have a new message',
                  actionTypeId: 'new_email_actions'
                });
              }
            }
          } catch (e) {
            console.error('Error parsing SSE event:', e);
          }
        };

        return () => {
          eventSource.close();
        };
      });
    }
  });

  // Derived labels list
  let allLabels = $derived(
    Array.from(new Set([...allEmails.flatMap(e => e.labels), ...customLabels]))
  );

  // OS dock/taskbar badge mirrors total unread.
  let totalUnread = $derived(allEmails.filter((e) => e.isUnread && !e.isTrash && !e.isSpam).length);
  $effect(() => {
    void setUnreadBadge(totalUnread);
  });

  let unreadCount = $derived.by(() => {
    const total = totalUnread;
    if (total === 0) return 0;
    if (scopedAccountIds.includes('all')) return `${total}`;
    const current = allEmails.filter(e => scopedAccountIds.includes(e.accountId) && e.isUnread && !e.isTrash && !e.isSpam).length;
    return `${current} / ${total}`;
  });

  let inboxCount = $derived.by(() => {
    const total = allEmails.filter(e => e.isUnread && !e.isArchived && !e.isTrash && !e.isSpam && !e.isDraft).length;
    if (total === 0) return 0;
    if (scopedAccountIds.includes('all')) return `${total}`;
    const current = allEmails.filter(e => scopedAccountIds.includes(e.accountId) && e.isUnread && !e.isArchived && !e.isTrash && !e.isSpam && !e.isDraft).length;
    return `${current} / ${total}`;
  });


  let viewCounts = $derived.by(() => {
    const getCountStr = (filterFn: (e: typeof allEmails[0]) => boolean) => {
      const total = allEmails.filter(filterFn).length;
      if (total === 0) return 0;
      if (scopedAccountIds.includes('all')) return `${total}`;
      const current = allEmails.filter(e => scopedAccountIds.includes(e.accountId) && filterFn(e)).length;
      return `${current} / ${total}`;
    };


    const counts: Record<string, string | number> = {};

    counts['inbox'] = getCountStr(e => e.isUnread && !e.isArchived && !e.isTrash && !e.isSpam && !e.isDraft);
    counts['reply-later'] = getCountStr(e => e.isReplyLater && !e.isTrash);
    counts['set-aside'] = getCountStr(e => e.isSetAside && !e.isTrash);
    counts['unread'] = getCountStr(e => e.isUnread && !e.isTrash && !e.isSpam);
    counts['sent'] = getCountStr(e => e.isUnread && e.labels.includes('Sent'));
    counts['drafts'] = getCountStr(e => e.isDraft);
    counts['starred'] = getCountStr(e => e.isUnread && e.isStarred && !e.isTrash);
    counts['github'] = getCountStr(e => e.isUnread && e.sender === 'GitHub' && !e.isTrash);
    counts['all-mail'] = getCountStr(e => e.isUnread && !e.isTrash);
    counts['spam'] = getCountStr(e => e.isUnread && e.isSpam);
    counts['trash'] = getCountStr(e => e.isUnread && e.isTrash);
    counts['feed'] = getCountStr(e => {
      if (e.isTrash || e.isSpam || !e.isUnread) return false;
      return isNewsletter({
        senderEmail: e.senderEmail,
        subject: e.subject,
        snippet: (e.body ?? '').replace(/<[^>]*>?/gm, ''),
        labels: e.labels,
      });
    });
    counts['screener'] = screenerQueue.length;
    counts['paper-trail'] = getCountStr(e => {
      if (e.isTrash || e.isSpam || !e.isUnread) return false;
      return bucketOf(e) === 'paper';
    });

    allLabels.forEach((lbl: string) => {
      counts[`label-${lbl}`] = getCountStr(e => !e.isTrash && e.isUnread && e.labels.some((l: string) => l.toLowerCase() === lbl.toLowerCase()));
    });

    return counts;
  });

  // ── First-time sender screener ────────────────────────────────────
  let screened = $state(loadScreened());
  let screenerQueue = $derived(
    firstTimeSenders(
      allEmails.filter((e) => scopedAccountIds.includes('all') || scopedAccountIds.includes(e.accountId)),
      screened,
      'all'
    )
  );


  // Unscreened first-time senders stay out of pure consumption views
  // until reviewed in the Screener. Queued (not deleted) and visible
  // there. Keys are account-scoped exactly like the queue, so an
  // approval in one scope never leaks into another. Explicit-intent
  // views (starred, reply-later, sent, drafts, labels) are exempt.
  let unscreenedKeys = $derived.by(() => {
    const set = new Set<string>();
    for (const acc of scopedAccountIds) {
      screenerQueue.forEach((s) => set.add(`${acc}:${s.email}`));
    }
    return set;
  });


  // Personal thread subject overrides, keyed accountUuid:threadId.
  // Loaded per real account; display-only overlay, provider subjects untouched.
  let subjectOverrides = $state<Record<string, string>>({});

  async function loadSubjectOverrides() {
    try {
      const api = await import('@kestrel/shared/api');
      const accounts = await api.listAccounts();
      const entries = await Promise.all(
        accounts.map(async (a: any) => {
          try {
            const rows = await api.listSubjectOverrides(a.id);
            return rows.map((r: any) => [`${a.id}:${r.thread_id}`, r.subject] as const);
          } catch {
            return [];
          }
        })
      );
      subjectOverrides = Object.fromEntries(entries.flat());
    } catch {
      // Offline: overrides stay empty until next load.
    }
  }

  function displaySubject(email: any): { subject: string; overridden: boolean } {
    const key = `${email.accountUuid ?? ''}:${email.threadId ?? ''}`;
    const override = subjectOverrides[key];
    if (override) return { subject: override, overridden: true };
    return { subject: email.subject, overridden: false };
  }

  function overrideFor(email: any): string | null {
    if (!email?.accountUuid || !email?.threadId) return null;
    return subjectOverrides[`${email.accountUuid}:${email.threadId}`] ?? null;
  }

  async function renameSubject(id: string, subject: string) {
    const email = allEmails.find((e) => e.id === id);
    if (!email?.accountUuid || !email?.threadId) {
      console.warn('renameSubject: no account/thread context, ignoring');
      return;
    }
    const key = `${email.accountUuid}:${email.threadId}`;
    const previous = subjectOverrides[key];
    subjectOverrides = { ...subjectOverrides, [key]: subject };
    try {
      const api = await import('@kestrel/shared/api');
      await api.setThreadSubject(email.threadId, email.accountUuid, subject);
    } catch {
      const next = { ...subjectOverrides };
      if (previous === undefined) delete next[key];
      else next[key] = previous;
      subjectOverrides = next;
    }
    loadSubjectOverrides();
  }

  async function clearSubject(id: string) {
    const email = allEmails.find((e) => e.id === id);
    if (!email?.accountUuid || !email?.threadId) {
      console.warn('clearSubject: no account/thread context, ignoring');
      return;
    }
    const key = `${email.accountUuid}:${email.threadId}`;
    const previous = subjectOverrides[key];
    const next = { ...subjectOverrides };
    delete next[key];
    subjectOverrides = next;
    try {
      const api = await import('@kestrel/shared/api');
      await api.clearThreadSubject(email.threadId, email.accountUuid);
    } catch {
      if (previous !== undefined) subjectOverrides = { ...subjectOverrides, [key]: previous };
    }
    loadSubjectOverrides();
  }
  let hiddenForReview = $derived(
    allEmails.filter(
      (e) =>
        (scopedAccountIds.includes('all') || scopedAccountIds.includes(e.accountId)) &&
        !e.isTrash &&
        scopedAccountIds.some((acc: string) => unscreenedKeys.has(`${acc}:${(e.senderEmail || '').trim().toLowerCase()}`))
    ).length
  );


  function allowSender(email: string) {
    screened = approveSender(email, screened, activeAccountId);
  }

  async function blockScreenedSender(email: string) {
    // Approve only after the block succeeds, so a failed request
    // leaves the sender in the queue instead of losing them.
    try {
      const api = await import('@kestrel/shared/api');
      await api.blockSender(email);
      screened = approveSender(email, screened, activeAccountId);
    } catch (e) {
      console.error('Failed to block sender', e);
    }
  }

  // ── Smart triage: archive stale low-value mail once a day ─────────
  let triageDone = $state(false);
  $effect(() => {
    if (!triageDone && authState.isAuthenticated && !isLoading && $smartTriageEnabled && shouldRunTriage()) {
      triageDone = true;
      const idSet = new Set(triageCandidates(allEmails.map((e) => ({ ...e, snippet: e.body ?? '' }))));
      markTriageRun();
      if (idSet.size === 0) return;
      const ids = [...idSet];
      allEmails = allEmails.map((e) => (idSet.has(e.id) ? { ...e, isArchived: true } : e));
      triggerUndoAction({
        title: `Smart triage archived ${ids.length} old message${ids.length === 1 ? '' : 's'}`,
        timeoutMs: 15000,
        onCommit: async () => {
          const { bulkAction } = await import('@kestrel/shared/api');
          await bulkAction(ids, 'archive', true).catch((err) => console.error('Triage archive failed:', err));
        },
        onUndo: () => {
          allEmails = allEmails.map((e) => (idSet.has(e.id) ? { ...e, isArchived: false } : e));
        },
        type: 'info',
      });
    }
  });

  // ── Clips library + thread sticky notes ──────────────────────────
  // Local-only personal data; never leaves the NAS.
  let clips = $state<any[]>([]);
  let threadNotes = $state<Record<string, string>>({});

  async function loadClips() {
    try {
      const api = await import('@kestrel/shared/api');
      clips = await api.listClips();
    } catch {
      // Offline: library stays as-is until next load.
    }
  }

  async function loadThreadNotes() {
    try {
      const api = await import('@kestrel/shared/api');
      const accounts = await api.listAccounts();
      const entries = await Promise.all(
        accounts.map(async (a: any) => {
          try {
            const rows = await api.listThreadNotes(a.id);
            return rows.map((r: any) => [`${a.id}:${r.thread_id}`, r.note] as const);
          } catch {
            return [];
          }
        })
      );
      threadNotes = Object.fromEntries(entries.flat());
    } catch {
      // Offline: notes stay empty until next load.
    }
  }

  function noteKey(accountUuid: string, threadId: string): string {
    return `${accountUuid}:${threadId}`;
  }

  function noteFor(email: any): string | null {
    if (!email?.accountUuid || !email?.threadId) return null;
    return threadNotes[noteKey(email.accountUuid, email.threadId)] ?? null;
  }

  async function saveThreadNote(id: string, note: string) {
    const email = allEmails.find((e) => e.id === id);
    if (!email?.accountUuid || !email?.threadId) return;
    const key = noteKey(email.accountUuid, email.threadId);
    const previous = threadNotes[key];
    threadNotes = { ...threadNotes, [key]: note };
    try {
      const api = await import('@kestrel/shared/api');
      await api.setThreadNote(email.threadId, email.accountUuid, note);
    } catch {
      const next = { ...threadNotes };
      if (previous === undefined) delete next[key];
      else next[key] = previous;
      threadNotes = next;
    }
  }

  async function clearThreadNote(id: string) {
    const email = allEmails.find((e) => e.id === id);
    if (!email?.accountUuid || !email?.threadId) return;
    const key = noteKey(email.accountUuid, email.threadId);
    const previous = threadNotes[key];
    const next = { ...threadNotes };
    delete next[key];
    threadNotes = next;
    try {
      const api = await import('@kestrel/shared/api');
      await api.clearThreadNote(email.threadId, email.accountUuid);
      loadThreadNotes();
    } catch {
      if (previous !== undefined) threadNotes = { ...threadNotes, [key]: previous };
    }
  }

  async function clipSelection(text: string) {
    const snippet = text.trim().slice(0, 2000);
    const email = activeEmail;
    if (!snippet || !email?.accountUuid) return;
    try {
      const api = await import('@kestrel/shared/api');
      const clip = await api.createClip(email.accountUuid, email.id, snippet);
      clips = [clip, ...clips];
      triggerUndoAction({
        title: 'Clipped to library',
        timeoutMs: 5000,
        onCommit: () => {},
        onUndo: async () => {
          try {
            await api.deleteClip(clip.id);
            clips = clips.filter((c) => c.id !== clip.id);
          } catch {
            loadClips();
          }
        },
        type: 'success',
      });
    } catch (e) {
      console.error('Failed to save clip', e);
    }
  }

  function jumpToClip(messageId: string) {
    const found = allEmails.find((e) => e.id === messageId);
    if (!found) {
      triggerUndoAction({
        title: 'Source message is not loaded',
        timeoutMs: 4000,
        onCommit: () => {},
        onUndo: () => {},
        type: 'info',
      });
      return;
    }
    currentView = 'all-mail';
    selectedThreadId = messageId; updateActiveTabForNavigation({ threadId: messageId });
    isMobileSidebarOpen = false;
  }

  async function deleteClip(id: string) {
    const snapshot = clips;
    clips = clips.filter((c) => c.id !== id);
    try {
      const api = await import('@kestrel/shared/api');
      await api.deleteClip(id);
    } catch (e) {
      console.error('Failed to delete clip', e);
      clips = snapshot;
    }
  }

  // ── Paper Trail routing ──────────────────────────────────────────
  // Order: user label pin wins, then sender override, then keywords.
  // Persisted locally; explicit pins always beat the classifier.
  const PIN_STORE_KEY = 'kestrel:mail:bucket_pins';

  function loadPins(): { labels: PinMap; senders: PinMap } {
    try {
      const raw = typeof localStorage !== 'undefined' ? localStorage.getItem(PIN_STORE_KEY) : null;
      const parsed = raw ? (JSON.parse(raw) as unknown) : {};
      if (typeof parsed !== 'object' || parsed === null) return { labels: {}, senders: {} };
      const p = parsed as Record<string, unknown>;
      const clean = (v: unknown, lowerKeys: boolean): PinMap => {
        if (typeof v !== 'object' || v === null || Array.isArray(v)) return {};
        const out: PinMap = {};
        for (const [k, val] of Object.entries(v as Record<string, unknown>)) {
          if (val === 'inbox' || val === 'paper' || val === 'feed') {
            out[lowerKeys ? k.toLowerCase() : k] = val;
          }
        }
        return out;
      };
      return { labels: clean(p.labels, false), senders: clean(p.senders, true) };
    } catch {
      return { labels: {}, senders: {} };
    }
  }

  let labelPins = $state<PinMap>(loadPins().labels);
  let senderPins = $state<PinMap>(loadPins().senders);
  let managingPins = $state(false);

  function persistPins() {
    try {
      if (typeof localStorage !== 'undefined') {
        localStorage.setItem(PIN_STORE_KEY, JSON.stringify({ labels: labelPins, senders: senderPins }));
      }
    } catch {
      // Non-fatal.
    }
  }

  function bucketOf(e: any): string | null {
    return resolveBucket(
      {
        senderEmail: e.senderEmail,
        subject: e.subject,
        snippet: (e.body ?? '').replace(/<[^>]*>?/gm, ''),
        labels: e.labels,
      },
      labelPins,
      senderPins
    );
  }

  function moveToPaperTrail(id: string) {
    const email = allEmails.find((e) => e.id === id);
    if (!email?.senderEmail) return;
    const key = email.senderEmail.trim().toLowerCase();
    const previous = senderPins[key];
    senderPins = { ...senderPins, [key]: 'paper' };
    persistPins();
    triggerUndoAction({
      title: `Future mail from ${email.senderEmail} goes to Paper Trail`,
      timeoutMs: 5000,
      onCommit: () => {},
      onUndo: () => {
        const next = { ...senderPins };
        if (previous === undefined) delete next[key];
        else next[key] = previous;
        senderPins = next;
        persistPins();
      },
      type: 'info',
    });
  }

  function unpinSender(email: string) {
    const next = { ...senderPins };
    delete next[email];
    senderPins = next;
    persistPins();
  }

  function pinLabel(label: string, bucket: string) {
    if (!bucket) {
      const next = { ...labelPins };
      delete next[label];
      labelPins = next;
    } else if (bucket === 'inbox' || bucket === 'paper' || bucket === 'feed') {
      labelPins = { ...labelPins, [label]: bucket };
    } else {
      return;
    }
    persistPins();
  }

  // ── Filtered thread list ─────────────────────────────────────────
  let threads = $derived(
    allEmails
      .filter(e => {
        if (!scopedAccountIds.includes('all') && !scopedAccountIds.includes(e.accountId)) return false;

        if (
          (currentView === 'inbox' ||
            currentView === 'all-mail' ||
            currentView === 'unread' ||
            currentView === 'feed') &&
            scopedAccountIds.some((acc: string) => unscreenedKeys.has(`${acc}:${(e.senderEmail || '').trim().toLowerCase()}`))
        )
          return false;

        if (currentView === 'inbox')    return !e.isArchived && !e.isTrash && !e.isSpam && !e.isDraft;
        if (currentView === 'reply-later') return e.isReplyLater && !e.isTrash;
        if (currentView === 'set-aside') return e.isSetAside && !e.isTrash;
        if (currentView === 'unread')   return e.isUnread && !e.isTrash && !e.isSpam;
        if (currentView === 'sent')     return e.labels.includes('Sent');
        if (currentView === 'drafts')   return e.isDraft;
        if (currentView === 'starred')  return e.isStarred && !e.isTrash;
        if (currentView === 'spam')     return e.isSpam;
        if (currentView === 'trash')    return e.isTrash;
        if (currentView === 'feed') {
          if (e.isTrash || e.isSpam) return false;
          return isNewsletter({
            senderEmail: e.senderEmail,
            subject: e.subject,
            snippet: (e.body ?? '').replace(/<[^>]*>?/gm, ''),
            labels: e.labels,
          });
        }
        if (currentView === 'paper-trail') {
          if (e.isTrash || e.isSpam) return false;
          return bucketOf(e) === 'paper';
        }
        if (currentView === 'github')   return e.sender === 'GitHub' && !e.isTrash;
        if (currentView === 'all-mail') return !e.isTrash;
        if (currentView.startsWith('label-')) {
          const lbl = currentView.replace('label-', '');
          return e.labels.some((l: string) => l.toLowerCase() === lbl.toLowerCase());
        }
        if (currentView.startsWith('category-')) {
          return inboxCategory(e) === currentView.replace('category-', '');
        }
        return true;
      })
      .sort((a, b) => new Date(b.timestamp).getTime() - new Date(a.timestamp).getTime())
      .map(e => {
        const shown = displaySubject(e);
        return {
        id: e.id,
        sender: e.sender,
        senderEmail: e.senderEmail,
        subject: shown.subject,
        subjectOverridden: shown.overridden,
        threadId: e.threadId,
        accountUuid: e.accountUuid,
        snippet: e.body.replace(/<[^>]*>?/gm, '').substring(0, 110) + '…',
        date: formatRelativeTime(e.timestamp, new Date($relativeTimeTick)),
        timestamp: e.timestamp,
        isUnread: e.isUnread,
        isStarred: e.isStarred,
      isReplyLater: e.isReplyLater,
      isSetAside: !!e.isSetAside,
        hasAttachment: false,
        labels: e.labels,
        category: e.category,
        provider: accounts.find(a => a.id === e.accountId)?.provider || 'unknown',
        accountColor: accounts.find(a => a.id === e.accountId)?.color || '#6B7280',
        accountName: accounts.find(a => a.id === e.accountId)?.name || 'Unknown Account'
        };
      })
  );

  let finalThreads = $derived(
    searchResults 
      ? searchResults.map(e => {
          const shown = displaySubject({ ...e, accountUuid: e.account_id,
          accountColor: accounts.find(a => a.id === e.account_id)?.color || '#6B7280',
          accountName: accounts.find(a => a.id === e.account_id)?.name || 'Unknown Account', threadId: e.thread_id, subject: e.subject || '(no subject)' });
          return {
          id: e.id,
          sender: e.sender_name || e.sender_email,
          senderEmail: e.sender_email,
          subject: shown.subject,
          subjectOverridden: shown.overridden,
          threadId: e.thread_id,
          accountUuid: e.account_id,
          accountColor: accounts.find(a => a.id === e.account_id)?.color || '#6B7280',
          accountName: accounts.find(a => a.id === e.account_id)?.name || 'Unknown Account',
          snippet: e.snippet || '',
          date: formatRelativeTime(new Date(e.date_received * 1000).toISOString(), new Date($relativeTimeTick)),
          timestamp: new Date(e.date_received * 1000).toISOString(),
          isUnread: !e.is_read,
          isStarred: false,
      isReplyLater: false,
      isSetAside: !!e.is_set_aside,
          hasAttachment: false,
          labels: [],
          category: classifyEmail(e)
          };
        })
      : threads
  );

  // Debounced search logic
  let searchTimeout: any;
  $effect(() => {
    if (searchQuery.trim().length > 0) {
      clearTimeout(searchTimeout);
      searchTimeout = setTimeout(() => {
        searchMessages(searchQuery.trim()).then(res => {
          searchResults = res.results;
        }).catch(err => {
          console.error("Search error:", err);
          searchResults = null;
        });
      }, 300);
    } else {
      searchResults = null;
    }
  });

  let activeEmail = $derived.by(() => {
    if (!selectedThreadId) return null;
    let base = allEmails.find(e => e.id === selectedThreadId);
    if (!base) return null;
    if (fullBodies[selectedThreadId]) {
      return { ...base, body: fullBodies[selectedThreadId].body_html || fullBodies[selectedThreadId].body_text || base.body };
    }
    return base;
  });

  let fullBodies = $state<Record<string, any>>({});

  $effect(() => {
    if (selectedThreadId && authState.isAuthenticated) {
      // Mark as read automatically when opened
      const email = untrack(() => allEmails.find(e => e.id === selectedThreadId));
      if (email && email.isUnread) {
        import('@kestrel/shared/api').then(api => {
          api.markAsRead(selectedThreadId!).catch(err => console.error(err));
        });
        untrack(() => {
          allEmails = allEmails.map(e => e.id === selectedThreadId ? { ...e, isUnread: false } : e);
        });
      }

      if (!fullBodies[selectedThreadId]) {
        import('@kestrel/shared/api').then(({ getMessage }) => {
          getMessage(selectedThreadId!).then(res => {
            fullBodies[selectedThreadId!] = res;
          }).catch(err => console.error('Failed to load full message:', err));
        });
      }
    }
  });

  // ── Email actions ────────────────────────────────────────────────
  function toggleReplyLater(id: string) {
    const email = allEmails.find(e => e.id === id);
    if (!email) return;
    const newState = !email.isReplyLater;
    allEmails = allEmails.map(e => e.id === id ? { ...e, isReplyLater: newState } : e);
  }
  function toggleSetAside(id: string) {
    const email = allEmails.find(e => e.id === id);
    if (!email) return;
    const newState = !email.isSetAside;
    allEmails = allEmails.map(e => e.id === id ? { ...e, isSetAside: newState } : e);
    import('@kestrel/shared/api').then(api => api.setAsideMessage(id, newState).catch(() => {
      allEmails = allEmails.map(e => e.id === id ? { ...e, isSetAside: !newState } : e);
    }));
  }
  function toggleStar(id: string) {
    const email = allEmails.find(e => e.id === id);
    if (!email) return;
    const newState = !email.isStarred;
    allEmails = allEmails.map(e => e.id === id ? { ...e, isStarred: newState } : e);
    import('@kestrel/shared/api').then(api => api.toggleStar(id, newState));
  }
  function toggleUnread(id: string) {
    const email = allEmails.find(e => e.id === id);
    if (!email) return;
    const newState = !email.isUnread;
    allEmails = allEmails.map(e => e.id === id ? { ...e, isUnread: newState } : e);
    import('@kestrel/shared/api').then(api => {
        if (!newState) api.markAsRead(id);
        // Note: The backend doesn't have a markAsUnread endpoint yet, only markAsRead, but we can do it via bulk if needed or ignore for now.
    });
  }
  function advanceSelectionAndModify(id: string, modification: any) {
    const idx = threads.findIndex(t => t.id === id);
    let nextId = selectedThreadId;
    if (selectedThreadId === id && idx !== -1) {
      const nextIdx = idx < threads.length - 1 ? idx + 1 : idx - 1;
      nextId = nextIdx >= 0 ? threads[nextIdx].id : null;
    }
    allEmails = allEmails.map(e => e.id === id ? { ...e, ...modification } : e);
    selectedThreadId = nextId;
  }

  function archive(id: string) {
    const email = allEmails.find(e => e.id === id);
    if (!email) return;
    const oldState = { isArchived: email.isArchived };
    const newState = !email.isArchived;

    advanceSelectionAndModify(id, { isArchived: newState });

    triggerUndoAction({
      title: newState ? 'Conversation archived' : 'Conversation unarchived',
      onCommit: async () => {
        const { archiveMessage } = await import('@kestrel/shared/api');
        await archiveMessage(id).catch(err => console.error('Failed to archive message:', err));
      },
      onUndo: () => {
        allEmails = allEmails.map(e => e.id === id ? { ...e, ...oldState } : e);
      },
      type: 'info',
    });
  }

  function trash(id: string) {
    const email = allEmails.find(e => e.id === id);
    if (!email) return;
    const oldState = { isTrash: email.isTrash };

    advanceSelectionAndModify(id, { isTrash: true });

    triggerUndoAction({
      title: 'Conversation moved to Trash',
      onCommit: async () => {
        const { trashMessage } = await import('@kestrel/shared/api');
        await trashMessage(id).catch(err => console.error('Failed to trash message:', err));
      },
      onUndo: () => {
        allEmails = allEmails.map(e => e.id === id ? { ...e, ...oldState } : e);
      },
      type: 'warning',
    });
  }

  function snooze(id: string, preset: SnoozePreset = get(mailSnoozeDefault)) {
    const email = allEmails.find(e => e.id === id);
    if (!email) return;
    const oldState = { isArchived: email.isArchived, snoozed_until: email.snoozed_until };
    const ts = resolveSnoozeTimestamp(preset);
    const label = snoozePresetLabel(preset);

    advanceSelectionAndModify(id, { isArchived: false, snoozed_until: ts });

    triggerUndoAction({
      title: `Conversation snoozed (${label.toLowerCase()})`,
      onCommit: async () => {
        const api = await import('@kestrel/shared/api');
        await api.apiClient.post(`/messages/${id}/snooze`, { snoozed_until: ts }).catch(console.error);
      },
      onUndo: () => {
        allEmails = allEmails.map(e => e.id === id ? { ...e, ...oldState } : e);
      },
      type: 'info',
    });
  }

  function reportSpam(id: string) {
    advanceSelectionAndModify(id, { isSpam: true, isTrash: true });
  }
  function navigatePeek(dir: 'prev' | 'next') {
    const idx = threads.findIndex(t => t.id === selectedThreadId);
    if (idx === -1) return;
    const next = dir === 'prev' ? idx - 1 : idx + 1;
    if (next >= 0 && next < threads.length) selectedThreadId = threads[next].id;
  }

  // Label Actions
  function renameLabel(oldVal: string, newVal: string) {
    allEmails = allEmails.map(e => ({
      ...e,
      labels: e.labels.map((l: string) => l === oldVal ? newVal : l)
    }));
    customLabels = customLabels.map((l: string) => l === oldVal ? newVal : l);
  }

  function deleteLabel(label: string) {
    allEmails = allEmails.map(e => ({
      ...e,
      labels: e.labels.filter((l: string) => l !== label)
    }));
    customLabels = customLabels.filter((l: string) => l !== label);
  }

  function createNewLabel(label: string) {
    customLabels = [...customLabels, label];
  }

  function applyLabel(threadId: string, label: string) {
    allEmails = allEmails.map(e => {
      if (e.id === threadId && !e.labels.includes(label)) {
        const newLabels = [...e.labels, label];
        import('@kestrel/shared/api').then(api => api.updateLabels(threadId, newLabels));
        return { ...e, labels: newLabels };
      }
      return e;
    });
  }

  function removeLabel(threadId: string, label: string) {
    allEmails = allEmails.map(e => {
      if (e.id === threadId) {
        const newLabels = e.labels.filter((l: string) => l !== label);
        import('@kestrel/shared/api').then(api => api.updateLabels(threadId, newLabels));
        return { ...e, labels: newLabels };
      }
      return e;
    });
  }

  function moveTo(threadId: string, folderOrLabel: string) {
    allEmails = allEmails.map(e => {
      if (e.id === threadId) {
        const newLabels = [folderOrLabel];
        import('@kestrel/shared/api').then(api => api.updateLabels(threadId, newLabels));
        return { ...e, labels: newLabels, isArchived: true };
      }
      return e;
    });
  }

  // Handlers for new email features
  function muteThread(id: string) {
    import('@kestrel/shared/api').then(api => api.muteMessage(id));
    applyLabel(id, 'Muted');
    archive(id);
  }
  function reportPhishing(id: string) {
    import('@kestrel/shared/api').then(api => api.reportPhishing(id));
    reportSpam(id);
  }
  function blockSender(emailAddress: string) {
    import('@kestrel/shared/api').then(api => api.blockSender(emailAddress));
  }
  function createEventFromEmail(id: string) {
    const parent = allEmails.find(e => e.id === id);
    if (!parent) return;
    const bodyText = (fullBodies[id] && (fullBodies[id].body_text || fullBodies[id].body_html)) || parent.body;
    
    const params = new URLSearchParams();
    params.set('title', parent.subject || 'New Event from Email');
    params.set('description', bodyText.substring(0, 500)); // Truncate if needed
    
    // In Tauri, use the deep link to launch the calendar.
    if ((window as any).__TAURI_INTERNALS__) {
      import('@tauri-apps/plugin-deep-link').then(({ onOpenUrl }) => {
        // We simulate a deep link internally or rely on OS handler
        // A simple way is to use window.location.href or a hidden anchor
        // Wait, window.open with a custom scheme works in most OS to trigger deep links.
        window.open(`kestrel://calendar/new?${params.toString()}`, '_self');
      }).catch(err => console.error(err));
    } else {
      const url = new URL(window.location.origin + '/calendar');
      url.search = params.toString();
      window.open(url.toString(), '_blank');
    }
  }
  function startBatchMode() {
    if (threads.length > 0) {
      batchReturn = {
        view: currentView,
        customViewId: activeCustomViewId,
        category: filterCategory,
        label: filterLabel,
        attachmentsOnly: filterAttachmentsOnly,
        dateRange: filterDateRange,
        selectedId: selectedThreadId,
      };
      batchQueue = threads.map((t: any) => t.id);
      batchIndex = 0;
      isBatchMode = true;
      focusMode.set(true);
      selectedThreadId = batchQueue[batchIndex]; updateActiveTabForNavigation({ threadId: selectedThreadId });
    }
  }
  function filterMessages(emailAddress: string) {
    // In a real app this would open the settings/filters modal prefilled with the sender
    searchQuery = `from:${emailAddress}`;
  }
  function downloadMessage(id: string) {
    import('@kestrel/shared/api').then(api => {
      const url = api.getEmlDownloadUrl(id);
      window.open(url, '_blank');
    });
  }

  function initiateReply(id: string) {
    initialReplyMode = 'reply';
    tabsStore.updateActiveTab({ threadId: id });
  }
  function initiateReplyAll(id: string) {
    initialReplyMode = 'reply_all';
    tabsStore.updateActiveTab({ threadId: id });
  }

  async function handleForwardAsAttachment(id: string) {
    try {
      const blob = await getRawEmlBlob(id);

      const reader = new FileReader();
      reader.onloadend = () => {
        const base64data = reader.result as string;

        const activeEmail = allEmails.find(e => e.id === id);
        composeInitialSubject = `Fwd: ${activeEmail?.subject || '(no subject)'}`;
        composeInitialTo = [];
        composeInitialBody = '';
        composeInitialAttachments = [{
          filename: `message-${id}.eml`,
          content_type: 'message/rfc822',
          base64_content: base64data,
          size: blob.size
        }];
        isComposeOpen = true;
      };
      reader.readAsDataURL(blob);
    } catch (e) {
      console.error("Failed to forward as attachment:", e);
      alert("Failed to download original message for forwarding.");
    }
  }

  function initiateForward(id: string) {
    initialReplyMode = 'forward';
    tabsStore.updateActiveTab({ threadId: id });
  }
  async function handleSendCompose(draft: { to: string; subject: string; body: string }) {
    isComposeOpen = false;
    const newMsg = {
      id: `sent-${Date.now()}`,
      accountId: activeAccountId,
      sender: 'Me',
      senderEmail: 'me@kestrel.dev',
      to: Array.isArray(draft.to) ? draft.to.join(', ') : draft.to,
      subject: draft.subject || '(no subject)',
      body: draft.body,
      timestamp: new Date().toISOString(),
      isUnread: false,
      isStarred: false,
      isReplyLater: false,
      isSetAside: false,
      isArchived: false,
      isTrash: false,
      isDraft: false,
      isSpam: false,
      hasAttachment: false,
      labels: ['Sent'],
      category: 'Primary'
    };
    allEmails = [newMsg, ...allEmails];
    import('@kestrel/shared/api').then(api => api.sendMessage(draft as any));
  }

  async function handleSendReply(id: string, text: string) {
    const parent = allEmails.find(e => e.id === id);
    if (!parent) return;
    const replyMsg = {
      id: `reply-${Date.now()}`,
      accountId: parent.accountId,
      sender: 'Me',
      senderEmail: 'me@kestrel.dev',
      to: parent.senderEmail,
      subject: `Re: ${parent.subject.replace(/^Re:\s*/i, '')}`,
      body: text,
      timestamp: new Date().toISOString(),
      isUnread: false,
      isStarred: false,
      isReplyLater: false,
      isSetAside: false,
      isArchived: false,
      isTrash: false,
      isDraft: false,
      isSpam: false,
      hasAttachment: false,
      labels: ['Sent'],
      category: 'Primary'
    };
    allEmails = [replyMsg, ...allEmails];
    if (isBatchMode) {
      toggleReplyLater(id);
      if (batchIndex < batchQueue.length - 1) {
        batchIndex++;
        selectedThreadId = batchQueue[batchIndex]; updateActiveTabForNavigation({ threadId: selectedThreadId });
      } else {
        exitBatch();
      }
    }
    import('@kestrel/shared/api').then(api => api.sendMessage({ account_id: '1', to: [parent.senderEmail || ''], subject: replyMsg.subject || '', body_text: text, thread_id: id } as any));
  }

  function handleCommandSelect(cmd: string) {
    if (cmd === 'compose') isComposeOpen = true;
    else if (cmd === 'inbox') { if (isBatchMode) exitBatch(false); currentView = 'inbox'; selectedThreadId = null; }
    else if (cmd === 'settings') {
      isCommandOpen = false;
      isSettingsOpen = true;
    }
    else if (cmd.startsWith('view-')) { if (isBatchMode) exitBatch(false); currentView = cmd.replace('view-', ''); selectedThreadId = null; }
  }

  // Bulk Actions
  function bulkArchive(ids: string[]) {
    allEmails = allEmails.map(e => ids.includes(e.id) ? { ...e, isArchived: true } : e);
    import('@kestrel/shared/api').then(api => api.bulkAction(ids, 'archive', true));
  }
  function bulkDelete(ids: string[]) {
    allEmails = allEmails.map(e => ids.includes(e.id) ? { ...e, isTrash: true } : e);
    import('@kestrel/shared/api').then(api => api.bulkAction(ids, 'trash', true));
  }
  function bulkToggleUnread(ids: string[], isUnread: boolean) {
    allEmails = allEmails.map(e => ids.includes(e.id) ? { ...e, isUnread } : e);
    import('@kestrel/shared/api').then(api => api.bulkAction(ids, 'mark_read', !isUnread));
  }
  function bulkToggleStar(ids: string[], isStarred: boolean) {
    allEmails = allEmails.map(e => ids.includes(e.id) ? { ...e, isStarred } : e);
    import('@kestrel/shared/api').then(api => api.bulkAction(ids, 'toggle_star', isStarred));
  }
  function bulkApplyLabel(ids: string[], label: string) {
    // If all selected already have it, we remove. Otherwise, we add.
    const allHaveLabel = ids.every(id => {
      const email = allEmails.find(e => e.id === id);
      return email && email.labels.includes(label);
    });

    if (allHaveLabel) {
      allEmails = allEmails.map(e => {
        if (ids.includes(e.id) && e.labels.includes(label)) {
          return { ...e, labels: e.labels.filter((l: string) => l !== label) };
        }
        return e;
      });
      import('@kestrel/shared/api').then(api => api.bulkAction(ids, 'remove_label', true, label));
    } else {
      allEmails = allEmails.map(e => {
        if (ids.includes(e.id) && !e.labels.includes(label)) {
          return { ...e, labels: [...e.labels, label] };
        }
        return e;
      });
      import('@kestrel/shared/api').then(api => api.bulkAction(ids, 'apply_label', true, label));
    }
  }

  // ── Keyboard shortcuts ───────────────────────────────────────────
  import { isTyping } from '$lib/utils/keyboard';
  import { parseKestrelDeepLink } from '@kestrel/shared';

  onMount(() => {
    initAuth();
    tabsStore.init();
    profilesStore.init();
    setPomodoroCompleteHandler(announcePomodoroPhase);

    // Pop-out compose window: hydrate from the staged draft.
    const nonce = popoutDraftNonce();
    if (nonce) {
      const draft = takePopoutDraft(nonce);
      if (draft) {
        composeInitialTo = draft.to;
        composeInitialSubject = draft.subject;
        composeInitialBody = draft.body;
        isComposeOpen = true;
      } else {
        // Storage partitions can isolate pop-out windows; never open silently empty.
        console.error('[popout] staged draft missing for nonce', nonce);
      }
    }
    
    // Deep Link Listener for OAuth Callbacks
    if ((window as any).__TAURI_INTERNALS__) {
      import('@tauri-apps/plugin-deep-link').then(({ onOpenUrl }) => {
        onOpenUrl((urls) => {
          for (const url of urls) {
            if (url.startsWith('kestrel://oauth/callback')) {
              isSettingsOpen = true;
              // We'd want to focus the accounts tab if we had one here, but isSettingsOpen exposes the shared SettingsModal.
              // We can also trigger a re-fetch of accounts here.
              // The simplest way to signal the settings modal to load accounts is toggling it open.
            }
            const link = parseKestrelDeepLink(url);
            if (link?.app === 'mail' && link.kind === 'thread') {
              // Select directly; fall back to all-mail only when the thread
              // isn't in the loaded list. The selected-thread effect below
              // loads the full body and marks it read.
              if (isBatchMode) exitBatch(false);
              if (!allEmails.some((e) => e.id === link.id)) currentView = 'all-mail';
              selectedThreadId = link.id; updateActiveTabForNavigation({ threadId: link.id });
              isMobileSidebarOpen = false;
            }
          }
        });
      }).catch(err => console.error("Failed to init deep-link plugin", err));
    }

    const handler = (e: KeyboardEvent) => {
      if (!authState.isAuthenticated) return;
      if (isTyping(e)) return;
      if ((e.ctrlKey || e.metaKey) && e.key === 'k') { e.preventDefault(); isCommandOpen = true; }
      if (selectedThreadId && (e.key === 'h' || e.key === 'H' || (e.key === 'R' && e.shiftKey))) { toggleReplyLater(selectedThreadId); }
      if (selectedThreadId && (e.key === 'b' || e.key === 'B')) { toggleSetAside(selectedThreadId); }
      // Advertised by CenterPeek's "Archive Email (e)" tooltip
      if (selectedThreadId && (e.key === 'e' || e.key === 'E')) { e.preventDefault(); archive(selectedThreadId); }
      if (isBatchMode && (e.key === 'Tab' || e.key === 'ArrowRight' || e.key === 'ArrowLeft')) {
        e.preventDefault();
        advanceBatch(e.shiftKey || e.key === 'ArrowLeft' ? -1 : 1);
      }
      if (currentView === 'reply-later' && !isBatchMode && (e.key === 'p' || e.key === 'P' || e.key === ' ')) {
        e.preventDefault();
        startBatchMode();
      }
      if (e.key === 'c') isComposeOpen = true;
      if (e.key === 'Escape') {
        if (isBatchMode) exitBatch();
        else selectedThreadId = null;
        isCommandOpen = false; isComposeOpen = false;
      }
    };
    window.addEventListener('keydown', handler);

    const unregisterTabs = registerShortcuts(window, {
      'open_tab_bg': (e) => {
        e.preventDefault();
        if (selectedThreadId) {
          tabsStore.openTab({ view: currentView, threadId: selectedThreadId, searchQuery }, true);
        }
      },
      'close_tab': (e) => {
        e.preventDefault();
        if (tabsStore.activeTabId) tabsStore.closeTab(tabsStore.activeTabId);
      },
      'next_tab': (e) => {
        e.preventDefault();
        tabsStore.cycleNext();
      },
      'prev_tab': (e) => {
        e.preventDefault();
        tabsStore.cyclePrev();
      },
      'restore_tab': (e) => {
        e.preventDefault();
        tabsStore.restoreTab();
      }
    });

    return () => {
      window.removeEventListener('keydown', handler);
      unregisterTabs();
      clearInterval(interval);
    };
  });
</script>

<AppShell bind:isMobileSidebarOpen>
  <ReauthBanner />
  <SyncErrorBanner />
  {#snippet sidebar()}
    <Sidebar
      {currentView}
      hideCounts={isBatchMode}
      onSelectView={(v: any) => { if (isBatchMode) exitBatch(false); currentView = v; selectedThreadId = null; activeCustomViewId = null; isMobileSidebarOpen = false; }}
      {customViews}
      {activeCustomViewId}
      onSelectCustomView={applyCustomView}
      onDeleteCustomView={removeCustomView}
      onUpdateCustomView={editCustomView}
      onSaveCustomView={saveCurrentView}
      onComposeClick={() => { isComposeOpen = true; isMobileSidebarOpen = false; }}
      onOpenMailSettings={() => { isMailSettingsOpen = true; isMobileSidebarOpen = false; }}
      bind:searchQuery
      {accounts}
      bind:activeAccountId
      {allLabels}
      onRenameLabel={renameLabel}
      onDeleteLabel={deleteLabel}
      onCreateNewLabel={createNewLabel}
      {inboxCount}
      {unreadCount}
      {viewCounts}
    />
  {/snippet}
  {#if !['screener', 'settings', 'clips'].includes(currentView)}
    <TabStrip />
  {/if}

    {#if
      (currentView === 'inbox' ||
        currentView === 'all-mail' ||
        currentView === 'unread' ||
        currentView === 'feed') &&
      hiddenForReview > 0}
      <div class="flex items-center justify-between px-6 py-2 border-b border-white/10 bg-emerald-500/5">
        <div class="text-xs text-neutral-400">
          {hiddenForReview} email{hiddenForReview === 1 ? '' : 's'} from new senders held for review
        </div>
        <button
          onclick={() => {
            if (isBatchMode) exitBatch(false);
            currentView = 'screener';
            selectedThreadId = null;
            isMobileSidebarOpen = false;
          }}
          class="px-3 py-1 bg-emerald-500/20 hover:bg-emerald-500/30 text-emerald-300 text-xs font-medium rounded-md transition-colors"
        >
          Open Screener
        </button>
      </div>
    {/if}
    {#if currentView === 'reply-later' && !isBatchMode && threads.length > 0}      <div class="flex items-center justify-between px-6 py-3 border-b border-white/10 bg-[#131313]">
        <div class="text-sm text-neutral-400">Press <kbd class="px-1.5 py-0.5 bg-white/10 rounded font-mono text-xs">P</kbd> or <kbd class="px-1.5 py-0.5 bg-white/10 rounded font-mono text-xs">Space</kbd> to start batch processing</div>
        <button onclick={startBatchMode} class="px-4 py-1.5 bg-blue-500 hover:bg-blue-600 text-white text-sm font-medium rounded-md transition-colors">
          Process All
        </button>
      </div>
    {/if}
    <!-- Mail panel: full width thread list, no reader pane -->
    <Breadcrumbs app="Mail" />
    {#if currentView === 'screener'}
      <ScreenerQueue
        senders={screenerQueue}
        active={currentView === 'screener'}
        onAllow={allowSender}
        onBlock={blockScreenedSender}
        onOpen={(id: string) => { selectedThreadId = id; }}
      />
    {:else if currentView === 'clips'}
      <ClipsLibrary
        clips={clips}
        onOpen={jumpToClip}
        onDelete={deleteClip}
      />
    {:else}
    {#if currentView === 'paper-trail'}
      <div class="px-6 py-2 border-b border-white/10 bg-[#131313] text-xs text-neutral-400 flex items-center justify-between">
        <span>Receipts and transactional mail live here. Your pins always beat the classifier.</span>
        <button
          onclick={() => (managingPins = !managingPins)}
          class="px-3 py-1 rounded-md bg-white/5 hover:bg-white/10 text-white transition-colors cursor-pointer"
        >
          {managingPins ? 'Done' : 'Manage routing'}
        </button>
      </div>
      {#if managingPins}
        <div class="px-6 py-3 border-b border-white/10 bg-[#101010] space-y-3 max-h-64 overflow-y-auto">
          <div>
            <p class="text-[10px] font-mono uppercase tracking-wider text-neutral-500 mb-1.5">Labels</p>
            {#if allLabels.length === 0}
              <p class="text-[11px] text-neutral-500">No labels yet.</p>
            {/if}
            {#each allLabels as lbl}
              <div class="flex items-center justify-between py-1">
                <span class="text-xs text-white truncate">{lbl}</span>
                <select
                  value={labelPins[lbl] ?? ''}
                  onchange={(e) => pinLabel(lbl, (e.currentTarget as HTMLSelectElement).value)}
                  aria-label="Route {lbl} to"
                  class="text-xs bg-white/5 border border-white/10 rounded px-1.5 py-1 text-white cursor-pointer"
                >
                  <option value="">Auto</option>
                  <option value="inbox">Inbox</option>
                  <option value="paper">Paper Trail</option>
                  <option value="feed">Feed</option>
                </select>
              </div>
            {/each}
          </div>
          <div>
            <p class="text-[10px] font-mono uppercase tracking-wider text-neutral-500 mb-1.5">Senders</p>
            {#if Object.keys(senderPins).length === 0}
              <p class="text-[11px] text-neutral-500">No sender overrides. Right-click any thread and pick “Send to Paper Trail”.</p>
            {/if}
            {#each Object.entries(senderPins) as [email, bucket]}
              <div class="flex items-center justify-between py-1">
                <span class="text-xs text-white truncate font-mono">{email} → {bucket}</span>
                <button
                  onclick={() => unpinSender(email)}
                  class="text-[11px] text-neutral-500 hover:text-red-400 cursor-pointer"
                >
                  Remove
                </button>
              </div>
            {/each}
          </div>
        </div>
      {/if}
    {/if}
    <ThreadList
      threads={finalThreads}
      {currentView}
      bind:activeCategory={filterCategory}
      bind:activeLabelFilter={filterLabel}
      bind:hasAttachmentFilterOnly={filterAttachmentsOnly}
      bind:activeDateRange={filterDateRange}
      onFilterChange={() => { if (isBatchMode) exitBatch(false); activeCustomViewId = null; }}
      {readerDocked}
      onToggleDock={() => { readerDocked = !readerDocked; }}
      {selectedThreadId}
      {allLabels}
      onSelectThread={(id: string) => {
        if (isBatchMode) exitBatch(false);
        selectedThreadId = id;
        import('@kestrel/shared/api').then(api => {
          api.markAsRead(id);
          api.getMessage(id).then(detail => {
            allEmails = allEmails.map(e => e.id === id ? {
              ...e,
              isUnread: false,
              body: detail.body_html || detail.body_text || detail.snippet || '',
              to: detail.recipients || e.to,
              conflict: detail.conflict ? {
                revision_id: detail.conflict.revision_id,
                revision_number: detail.conflict.revision_number
              } : undefined
            } : e);
          });
        });
      }}
      onToggleStar={toggleStar}
      onToggleReplyLater={toggleReplyLater}
      onArchive={archive}
      onDelete={trash}
      onSnooze={snooze}
      onToggleUnread={toggleUnread}
      onBulkArchive={bulkArchive}
      onBulkDelete={bulkDelete}
      onBulkToggleUnread={bulkToggleUnread}
      onBulkToggleStar={bulkToggleStar}
      onBulkApplyLabel={bulkApplyLabel}
      onApplyLabel={applyLabel}
      onMoveTo={moveTo}
      onMoveToPaperTrail={moveToPaperTrail}
      onReply={initiateReply}
      onReplyAll={initiateReplyAll}
      onForward={initiateForward}
      onMute={muteThread}
      onReportSpam={reportSpam}
      onOpenMobileSidebar={() => isMobileSidebarOpen = true}
      onRetryOutbox={(id: string) => {
        const email = allEmails.find(e => e.id === id);
        if (email) {
          updateOutboxItem(id, { status: 'sending' });
          allEmails = allEmails.map(e => e.id === id ? { ...e, outboxStatus: 'sending' } : e);
          import('@kestrel/shared/api').then(api => {
            api.sendMessage({ account_id: '1', to: [email.to], subject: email.subject || '', body_text: email.body } as any).then(() => {
              removeOutboxItem(id);
              allEmails = allEmails.filter(e => e.id !== id);
            }).catch((err) => {
              const item = getOutboxItems().find(i => i.id === id);
              if (item) {
                const nextRetry = item.retry_count + 1;
                const newStatus = nextRetry >= 5 ? 'failed' : 'pending';
                updateOutboxItem(id, {
                  status: newStatus,
                  retry_count: nextRetry,
                  last_error: err instanceof Error ? err.message : String(err),
                });
                allEmails = allEmails.map(e => e.id === id ? { ...e, outboxStatus: newStatus } : e);
              }
            });
          });
        }
      }}
      onDiscardOutbox={(id: string) => {
        removeOutboxItem(id);
        allEmails = allEmails.filter(e => e.id !== id);
      }}
    />
    {/if}
    
    <!-- Mobile FAB for Compose -->
    <button
      onclick={() => isComposeOpen = true}
      aria-label="Compose new email"
      class="lg:hidden fixed bottom-20 right-6 w-14 h-14 bg-blue-500 rounded-full flex items-center justify-center shadow-[0_4px_20px_rgba(59,130,246,0.4)] text-white hover:bg-blue-600 transition-transform active:scale-95 z-30"
    >
      <svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21.174 6.812a1 1 0 0 0-3.986-3.987L3.842 16.174a2 2 0 0 0-.5.83l-1.321 4.352a.5.5 0 0 0 .623.622l4.353-1.32a2 2 0 0 0 .83-.497z"/><path d="m15 5 4 4"/></svg>
    </button>

  <!-- Mobile Bottom Navigation Bar -->
  <div class="lg:hidden fixed bottom-0 left-0 right-0 h-16 bg-[#131313] border-t border-white/5 flex items-center justify-around z-40 px-2 pb-safe">
    <button class="flex flex-col items-center justify-center w-16 h-full text-blue-400">
      <svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="0 0 24 24" fill="currentColor" stroke="none"><rect width="20" height="16" x="2" y="4" rx="2"/><path d="m22 7-8.97 5.7a1.94 1.94 0 0 1-2.06 0L2 7"/></svg>
      <span class="text-[10px] mt-1 font-medium">Mail</span>
    </button>
    <button class="flex flex-col items-center justify-center w-16 h-full text-[var(--color-text-secondary)]">
      <svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z"/></svg>
      <span class="text-[10px] mt-1 font-medium">Chat</span>
    </button>
    <button class="flex flex-col items-center justify-center w-16 h-full text-[var(--color-text-secondary)]">
      <svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2"/><circle cx="9" cy="7" r="4"/><path d="M22 21v-2a4 4 0 0 0-3-3.87"/><path d="M16 3.13a4 4 0 0 1 0 7.75"/></svg>
      <span class="text-[10px] mt-1 font-medium">Meet</span>
    </button>
  </div>

  <!-- Center peek modal overlay -->
    {#if activeEmail}
    <CenterPeek
      email={activeEmail}
      docked={readerDocked}
      initialReplyMode={initialReplyMode}
      onClose={() => {
        if (isBatchMode) exitBatch();
        else {
          selectedThreadId = null;
          initialReplyMode = null;
        }
      }}
      onNavigate={navigatePeek}
      hasPrev={threads.findIndex(t => t.id === selectedThreadId) > 0}
      hasNext={threads.findIndex(t => t.id === selectedThreadId) < threads.length - 1}
      onArchive={archive}
      onDelete={trash}
      onSnooze={snooze}
      onToggleStar={toggleStar}
      onToggleReplyLater={toggleReplyLater} onToggleSetAside={toggleSetAside}
      onClipSelection={clipSelection}
      threadNote={activeEmail ? noteFor(activeEmail) : null}
      onSaveNote={(note: string) => activeEmail && saveThreadNote(activeEmail.id, note)}
      onClearNote={() => activeEmail && clearThreadNote(activeEmail.id)}
      subjectOverride={overrideFor(activeEmail)}
      onRenameSubject={renameSubject}
      onClearSubject={clearSubject}
      isBatchMode={isBatchMode}
      batchIndex={batchIndex}
      batchTotal={batchQueue.length}
      onSkipNext={() => {
        if (batchIndex < batchQueue.length - 1) {
          advanceBatch(1);
        } else {
          exitBatch();
        }
      }}
      onExitBatch={() => {
        exitBatch();
      }}
      onToggleUnread={toggleUnread}
      onAddLabel={applyLabel}
      onRemoveLabel={removeLabel}
      onMoveTo={moveTo}
      onSendReply={handleSendReply}
          onPopOut={(type: string, recipients: string[], body: string) => {
            const baseSubject = activeEmail?.subject || '';
            const subject = baseSubject.toLowerCase().startsWith('re:') || baseSubject.toLowerCase().startsWith('fwd:')
              ? baseSubject
              : (type === 'forward' ? `Fwd: ${baseSubject}` : `Re: ${baseSubject}`);
            openComposePopout({ to: recipients, subject, body }).catch((e) => {
              // Fall back to the in-app composer when the pop-out fails.
              console.error('Pop-out failed, using in-app composer', e);
              composeInitialTo = recipients;
              composeInitialSubject = subject;
              composeInitialBody = body;
              isComposeOpen = true;
            });
          }}
      allLabels={allLabels}
      onReportSpam={reportSpam}
      onMute={muteThread}
      onReportPhishing={reportPhishing}
      onBlockSender={blockSender}
      onCreateEvent={createEventFromEmail}
      onFilterMessages={filterMessages}
      onDownloadMessage={downloadMessage}
      onForwardAsAttachment={handleForwardAsAttachment}
    />
  {/if}

  <ComposeModal
    isOpen={isComposeOpen}
    initialAttachments={composeInitialAttachments}
    onClose={() => isComposeOpen = false}
    onSend={async (draft: { to: string[], cc?: string[], bcc?: string[], subject: string, body: string }) => {
      const draftData = {
        to: Array.isArray(draft.to) ? draft.to.join(', ') : draft.to,
        subject: draft.subject,
        body: draft.body,
      };

      if (!navigator.onLine) {
        const newId = enqueueOutboxItem({
          account_id: activeAccountId || '1',
          to: Array.isArray(draft.to) ? draft.to.join(', ') : draft.to,
          cc: Array.isArray(draft.cc) ? draft.cc.join(', ') : draft.cc,
          bcc: Array.isArray(draft.bcc) ? draft.bcc.join(', ') : draft.bcc,
          subject: draft.subject,
          body_html: draft.body,
        });

        const newMsg = {
          id: newId,
          accountId: activeAccountId || '1',
          sender: 'Me',
          senderEmail: 'me@kestrel.dev',
          to: Array.isArray(draft.to) ? draft.to.join(', ') : draft.to,
          subject: draft.subject || '(no subject)',
          body: draft.body,
          timestamp: new Date().toISOString(),
          isUnread: false,
          isStarred: false,
      isReplyLater: false,
      isSetAside: false,
          isArchived: false,
          isTrash: false,
          isDraft: false,
          isSpam: false,
          hasAttachment: false,
          labels: ['Outbox'],
          category: 'Primary',
          isOutbox: true,
          outboxStatus: 'pending'
        };
        allEmails = [newMsg, ...allEmails];
        isComposeOpen = false;
        if (popoutDraftNonce()) window.close();
        return;
      }

      try {
        const api = await import('@kestrel/shared/api');
        await api.sendMessage(draftData as any);
        isComposeOpen = false;
        if (popoutDraftNonce()) window.close();
      } catch (err) {
        console.error('Failed to send message:', err);
        // If network error, fallback to outbox
        const newId = enqueueOutboxItem({
          account_id: activeAccountId || '1',
          to: Array.isArray(draft.to) ? draft.to.join(', ') : draft.to,
          cc: Array.isArray(draft.cc) ? draft.cc.join(', ') : draft.cc,
          bcc: Array.isArray(draft.bcc) ? draft.bcc.join(', ') : draft.bcc,
          subject: draft.subject,
          body_html: draft.body,
        });
        const newMsg = {
          id: newId,
          accountId: activeAccountId || '1',
          sender: 'Me',
          senderEmail: 'me@kestrel.dev',
          to: Array.isArray(draft.to) ? draft.to.join(', ') : draft.to,
          subject: draft.subject || '(no subject)',
          body: draft.body,
          timestamp: new Date().toISOString(),
          isUnread: false,
          isStarred: false,
      isReplyLater: false,
      isSetAside: false,
          isArchived: false,
          isTrash: false,
          isDraft: false,
          isSpam: false,
          hasAttachment: false,
          labels: ['Outbox'],
          category: 'Primary',
          isOutbox: true,
          outboxStatus: 'pending'
        };
        allEmails = [newMsg, ...allEmails];
        isComposeOpen = false;
        if (popoutDraftNonce()) window.close();
      }
    }}
  />

  <CommandPalette 
    isOpen={isCommandOpen} 
    onClose={() => isCommandOpen = false} 
    onSelectCommand={handleCommandSelect}
  />
  <SettingsModal
    isOpen={isSettingsOpen}
    onClose={() => isSettingsOpen = false}
  />
  <MailSettingsModal
    isOpen={isMailSettingsOpen}
    onClose={() => isMailSettingsOpen = false}
  />
  <UndoToast />
</AppShell>
