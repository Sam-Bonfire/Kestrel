<script lang="ts">
  import { formatProfileScope, profilesStore } from '$lib/stores/profilesStore.svelte.js';
  import {
    Inbox,
    CircleDot,
    Send,
    FileText,
    Mail,
    Newspaper,
    AlertTriangle,
    Trash2,
    Settings,
    PenSquare,
    Search,
    Tag,
    ChevronDown,
    ChevronRight, Clock,
    Star,
    Check,
    Folder,
    Briefcase,
    Bell,
    Sparkles,
    Coins,
    CreditCard,
    Receipt,
    UserCheck,
    Users,
    Terminal,
    BookOpen,
    Reply,
    GitBranch,
    AlertCircle,
    Info,
    X,
    Plus,
    Scissors
  } from 'lucide-svelte';
  import RichTextSignature from './RichTextSignature.svelte';
  import { PomodoroWidget } from '@kestrel/shared/components';
  import {
    mailDefaultLandingView,
    mailSignature,
    labelCustomizations,
    getLabelStyle,
    getFlattenedLabels,
    type LabelMeta,
    Dropdown
  } from '@kestrel/shared';
  import { onMount } from 'svelte';
  import { slide, scale, fade } from 'svelte/transition';

  export interface Account {
    id: string;
    name: string;
    email: string;
    color: string;
  }

  let {
    currentView = 'inbox',
    onSelectView = (view: string) => {},
    onComposeClick = () => {},
    searchQuery = $bindable(''),
    accounts = [] as Account[],
    activeAccountId = $bindable('all'),
    allLabels = [] as string[],
    onRenameLabel = (oldVal: string, newVal: string) => {},
    onDeleteLabel = (label: string) => {},
    onCreateNewLabel = (label: string) => {},
    inboxCount = 0 as string | number,
    unreadCount = 0 as string | number,
    viewCounts = {} as Record<string, string | number>,
    onOpenMailSettings = () => {},
    customViews = [] as { id: string; name: string; icon?: string }[],
    activeCustomViewId = null as string | null,
    onSelectCustomView = (id: string) => {},
    onDeleteCustomView = (id: string) => {},
    onUpdateCustomView = (id: string, patch: { name?: string; icon?: string }) => {},
    onSaveCustomView = (name: string) => {},
    hideCounts = false
  } = $props<{
    currentView?: string;
    onSelectView?: (view: string) => void;
    onComposeClick?: () => void;
    searchQuery?: string;
    accounts?: Account[];
    activeAccountId?: string;
    allLabels?: string[];
    onRenameLabel?: (oldVal: string, newVal: string) => void;
    onDeleteLabel?: (label: string) => void;
    onCreateNewLabel?: (label: string) => void;
    inboxCount?: string | number;
    unreadCount?: string | number;
    viewCounts?: Record<string, string | number>;
    onOpenMailSettings?: () => void;
    customViews?: { id: string; name: string; icon?: string }[];
    activeCustomViewId?: string | null;
    onSelectCustomView?: (id: string) => void;
    onDeleteCustomView?: (id: string) => void;
    onUpdateCustomView?: (id: string, patch: { name?: string; icon?: string }) => void;
    onSaveCustomView?: (name: string) => void;
    hideCounts?: boolean;
  }>();

  let newViewName = $state('');

  // Custom views overflow (K-1470): cap the rows so a long view list
  // cannot push labels and folders out of the sidebar.
  const MAX_VISIBLE_VIEWS = 4;
  let viewsExpanded = $state(false);
  let visibleCustomViews = $derived(
    viewsExpanded ? customViews : customViews.slice(0, MAX_VISIBLE_VIEWS)
  );

  function handleSaveView() {
    if (newViewName.trim()) {
      onSaveCustomView(newViewName);
      newViewName = '';
    }
  }

  // Preset folders
  const folders = [
    { id: 'inbox',    label: 'Inbox',    icon: Inbox,         color: 'text-blue-400'   },
    { id: 'reply-later', label: 'Reply Later', icon: Clock, color: 'text-orange-400' },
    { id: 'set-aside', label: 'Set Aside', icon: BookOpen, color: 'text-cyan-400' },
    { id: 'unread',   label: 'Unread',   icon: CircleDot,     color: 'text-emerald-400'},
    { id: 'sent',     label: 'Sent',     icon: Send,          color: 'text-violet-400' },
    { id: 'outbox',   label: 'Outbox',   icon: Send,          color: 'text-neutral-400' },
    { id: 'drafts',   label: 'Drafts',   icon: FileText,      color: 'text-amber-400'  },
    { id: 'starred',  label: 'Starred',  icon: Star,          color: 'text-yellow-400' },
    { id: 'github',   label: 'GitHub',   icon: GitBranch,      color: 'text-indigo-400' },
    { id: 'all-mail', label: 'All Mail', icon: Mail,          color: 'text-pink-400'   },
    { id: 'spam',     label: 'Spam',     icon: AlertTriangle, color: 'text-orange-400' },
    { id: 'trash',    label: 'Trash',    icon: Trash2,        color: 'text-red-400'    },
    { id: 'feed',     label: 'Feed',     icon: Newspaper,      color: 'text-teal-400'   },
    { id: 'paper-trail', label: 'Paper Trail', icon: Receipt, color: 'text-stone-400' },
    { id: 'screener', label: 'Screener', icon: UserCheck,     color: 'text-emerald-400'},
    { id: 'clips', label: 'Clips', icon: Scissors, color: 'text-amber-400'},
  ] as const;

  // Icons map for dynamic rendering
  const iconMapping: Record<string, any> = {
    Tag, Briefcase, Bell, Sparkles, Coins, FileText, CreditCard, Receipt,
    UserCheck, Users, Terminal, BookOpen, Send, Reply, GitBranch, AlertCircle,
    Inbox, Info
  };

  // Color config mappings
  const colorConfigs: Record<string, { dot: string; text: string }> = {
    blue: { dot: 'bg-blue-500', text: 'text-blue-400' },
    purple: { dot: 'bg-purple-500', text: 'text-purple-400' },
    green: { dot: 'bg-emerald-500', text: 'text-emerald-400' },
    orange: { dot: 'bg-orange-500', text: 'text-orange-400' },
    rose: { dot: 'bg-rose-500', text: 'text-rose-400' },
    amber: { dot: 'bg-amber-500', text: 'text-amber-400' },
    teal: { dot: 'bg-teal-500', text: 'text-teal-400' }
  };

  let activeAccount = $derived(activeAccountId === 'all' ? { id: 'all', name: 'All Inboxes', email: 'Unified Inbox', color: '#6B7280' } : accounts.find((a: Account) => a.id === activeAccountId));

  let labelsExpanded = $state(true);
  let categoriesExpanded = $state(false);
  let collapsedLabels = $state<Record<string, boolean>>({});

  // Context Menu state
  let contextMenu = $state<{ x: number; y: number; label: string } | null>(null);

  // Custom view editor state (rename + icon, mirrors the label menu)
  let viewMenu = $state<{ x: number; y: number; id: string } | null>(null);
  let viewEditName = $state('');
  let viewEditIcon = $state('Tag');
  let showViewIcons = $state(false);
  let viewNameInput: HTMLInputElement | undefined = $state(undefined);
  let labelNameInput: HTMLInputElement | undefined = $state(undefined);

  // Focus menu inputs on open (user-initiated menus; no autofocus attribute).
  $effect(() => {
    if (viewMenu) viewNameInput?.focus();
  });
  $effect(() => {
    if (contextMenu) labelNameInput?.focus();
  });

  function openViewEditor(id: string, x: number, y: number) {
    const view = customViews.find((v: { id: string; name: string; icon?: string }) => v.id === id);
    if (!view) return;
    viewEditName = view.name;
    viewEditIcon = view.icon || 'Tag';
    showViewIcons = false;
    viewMenu = { x, y, id };
  }

  function saveViewEditor(close: boolean) {
    if (!viewMenu) return;
    const name = viewEditName.trim();
    if (name) onUpdateCustomView(viewMenu.id, { name, icon: viewEditIcon });
    if (close) viewMenu = null;
  }
  let showIconsDropdown = $state(false);
  let showColorsDropdown = $state(false);
  let showNestingDropdown = $state(false);
  let editName = $state('');
  let editParent = $state('');
  let editIcon = $state('Tag');
  let editColor = $state('blue');

  // Settings state
  let showAccountDropdown = $state(false);
  let newProfileName = $state('');
  let newProfileAccounts = $state<string[]>([]);

  let showProfileMenu = $state(false);

  let isDeletingConfirmOpen = $state(false);
  let deletingLabelName = $state('');
  let isCreatingLabelOpen = $state(false);
  let newLabelNameInput = $state('');
  let newLabelParentInput = $state('');

  let sidebarWidth = $state(256);
  let isResizing = $state(false);

  function handlePointerMove(e: PointerEvent) {
    if (isResizing) {
      sidebarWidth = Math.max(200, Math.min(e.clientX, 600));
    }
  }

  function handlePointerUp() {
    if (isResizing) {
      isResizing = false;
    }
  }

  // Compute nested/flattened labels
  let flattenedLabels = $derived(
    getFlattenedLabels(allLabels, collapsedLabels)
  );

  function toggleLabelCollapse(labelName: string, e: MouseEvent) {
    e.stopPropagation();
    collapsedLabels = {
      ...collapsedLabels,
      [labelName]: !collapsedLabels[labelName]
    };
  }

  function handleLabelContextMenu(labelName: string, e: MouseEvent) {
    e.preventDefault();
    const style = getLabelStyle(labelName, $labelCustomizations);
    const parts = labelName.split('/');
    editName = parts.pop() || '';
    editParent = parts.join('/');
    editIcon = style.iconName;
    editColor = style.colorName;
    
    showIconsDropdown = false;
    showColorsDropdown = false;
    showNestingDropdown = false;

    contextMenu = {
      x: e.clientX,
      y: e.clientY,
      label: labelName
    };
  }

  function saveLabelCustomization(closeMenu = false) {
    if (!contextMenu) return;
    const currentLabel = contextMenu.label;
    let parentPath = editParent ? `${editParent}/` : '';
    const newFullName = parentPath + editName.trim();

    if (editName.trim() && newFullName !== currentLabel) {
      onRenameLabel(currentLabel, newFullName);
      labelCustomizations.update(c => {
        const updated = { ...c };
        delete updated[currentLabel];
        updated[newFullName] = { iconName: editIcon, colorName: editColor };
        return updated;
      });
      contextMenu.label = newFullName; // Update reference for subsequent saves
    } else {
      labelCustomizations.update(c => ({
        ...c,
        [currentLabel]: { iconName: editIcon, colorName: editColor }
      }));
    }
    if (closeMenu) {
      contextMenu = null;
    }
  }

  function handleCreateLabel() {
    if (newLabelNameInput.trim()) {
      const fullName = newLabelParentInput 
        ? `${newLabelParentInput}/${newLabelNameInput.trim()}`
        : newLabelNameInput.trim();
      onCreateNewLabel(fullName);
      newLabelNameInput = '';
      newLabelParentInput = '';
      isCreatingLabelOpen = false;
    }
  }

  onMount(() => {
    const handleGlobalClick = () => {
      if (contextMenu) contextMenu = null;
      showAccountDropdown = false;
    };
    window.addEventListener('click', handleGlobalClick);
    return () => window.removeEventListener('click', handleGlobalClick);
  });
</script>

<svelte:window onpointermove={handlePointerMove} onpointerup={handlePointerUp} />

<aside class="h-screen bg-[var(--color-canvas-card)] border-r border-[var(--color-border-hairline)] flex flex-col font-sans select-none shrink-0 relative transition-[width] duration-75" style="width: {sidebarWidth}px">

  <!-- Drag Handle -->
  <div 
    class="absolute right-0 top-0 bottom-0 w-1 cursor-col-resize hover:bg-blue-500/50 transition-colors z-50"
    role="separator"
    aria-label="Drag to resize sidebar"
    onpointerdown={(e) => { isResizing = true; e.preventDefault(); }}
  ></div>

  <!-- Profile Header / Account Switcher at the Top -->
  <div id="profile-section" class="p-4 flex items-center justify-between mb-1 border-b border-[var(--color-border-hairline)]/30 shrink-0" data-tauri-drag-region>
    <div class="flex items-center gap-3 flex-1">
      <div 
        class="w-8 h-8 rounded-lg flex items-center justify-center font-mono text-sm font-semibold text-white select-none shrink-0" 
        style="background-color: {activeAccount?.color || 'rgba(255,255,255,0.1)'}"
      >
        {(activeAccount?.name || 'K')[0].toUpperCase()}
      </div>
      <div class="flex flex-col flex-1 relative">
        <Dropdown isOpen={showAccountDropdown} onClose={() => showAccountDropdown = false}>
          {#snippet trigger()}
            <button
              onclick={(e) => { e.stopPropagation(); showAccountDropdown = !showAccountDropdown; }}
              class="flex items-center gap-1.5 text-xs font-semibold text-white cursor-pointer hover:text-neutral-200 transition-colors w-full text-left justify-between pr-2 border-none bg-transparent"
            >
              <span class="truncate">{activeAccount?.name || 'All Inboxes'}</span>
              <ChevronDown class="w-3.5 h-3.5 text-[var(--color-text-secondary)] shrink-0 transition-transform {showAccountDropdown ? 'rotate-180' : ''}" />
            </button>
          {/snippet}
          {#snippet content()}
            <div class="w-48 py-1 font-sans text-xs">
              <div class="px-3 py-1 text-[10px] uppercase tracking-wide text-[var(--color-text-secondary)]">Profiles</div>
              {#each profilesStore.profiles as profile}
                <button
                  onclick={() => {
                    profilesStore.setActiveProfile(profile.id);
                    showAccountDropdown = false;
                  }}
                  class="w-full flex items-center gap-2 px-3 py-2 text-left hover:bg-[var(--color-canvas-hover)] transition-colors text-white cursor-pointer border-none bg-transparent"
                >
                  <div class="w-2 h-2 rounded-full" style="background-color: #6B7280"></div>
                  <div class="flex flex-col min-w-0">
                    <span class="truncate">{profile.name}</span>
                    <span class="text-[10px] text-[var(--color-text-secondary)] truncate">
                      {formatProfileScope(profile.scope)}
                    </span>
                  </div>
                  {#if profile.id === profilesStore.activeProfileId}
                    <Check class="w-3 h-3 text-blue-400 ml-auto" />
                  {/if}
                </button>
              {/each}
              {#if profilesStore.activeProfileId !== 'default'}
                <button
                  onclick={() => {
                    profilesStore.deleteProfile(profilesStore.activeProfileId);
                    showAccountDropdown = false;
                  }}
                  class="w-full text-left px-3 py-1.5 text-red-400/80 hover:text-red-300 hover:bg-[var(--color-canvas-hover)] transition-colors text-[11px] cursor-pointer border-none bg-transparent"
                >
                  Delete active profile
                </button>
              {/if}
              <div class="border-t border-white/5 mt-1 pt-1 px-3 py-1.5">
                <input
                  placeholder="New profile name"
                  bind:value={newProfileName}
                  onkeydown={(e) => { if (e.key === 'Enter') e.preventDefault(); }}
                  class="w-full px-2 py-1 rounded bg-[var(--color-canvas-hover)] text-white text-[11px] border border-white/10 outline-none focus:border-blue-400/50 placeholder:text-[var(--color-text-secondary)]"
                />
                <div class="mt-1 flex flex-col gap-0.5">
                  {#each accounts as account (account.id)}
                    <label class="flex items-center gap-2 px-1 py-0.5 text-[11px] text-white cursor-pointer">
                      <input type="checkbox" bind:group={newProfileAccounts} value={account.id} class="accent-blue-500" />
                      <span class="w-2 h-2 rounded-full shrink-0" style="background-color: {account.color}"></span>
                      <span class="truncate">{account.name}</span>
                    </label>
                  {/each}
                </div>
                <button
                  onclick={() => {
                    const name = newProfileName.trim();
                    if (!name) return;
                    profilesStore.addProfile(
                      name,
                      newProfileAccounts.length > 0
                        ? { kind: 'selected', accountIds: [...newProfileAccounts] }
                        : { kind: 'all' },
                    );
                    newProfileName = '';
                    newProfileAccounts = [];
                    showAccountDropdown = false;
                  }}
                  class="mt-1 w-full text-left px-1 py-1 text-[var(--color-text-secondary)] hover:text-white hover:bg-[var(--color-canvas-hover)] transition-colors text-[11px] cursor-pointer border-none bg-transparent"
                >
                  + Add Profile
                </button>
              </div>
              <div class="border-t border-white/5 mt-1 pt-1">
                <div class="px-3 py-1 text-[10px] uppercase tracking-wide text-[var(--color-text-secondary)]">Accounts</div>
                <button
                  onclick={() => {
                    activeAccountId = 'all';
                    showAccountDropdown = false;
                  }}
                  class="w-full flex items-center gap-2 px-3 py-2 text-left hover:bg-[var(--color-canvas-hover)] transition-colors text-white cursor-pointer border-none bg-transparent"
                >
                  <div class="w-2 h-2 rounded-full" style="background-color: #6B7280"></div>
                  <span class="truncate">All Inboxes</span>
                  {#if activeAccountId === 'all'}
                    <Check class="w-3 h-3 text-blue-400 ml-auto" />
                  {/if}
                </button>
                {#each accounts as account (account.id)}
                  <button
                    onclick={() => {
                      activeAccountId = account.id;
                      showAccountDropdown = false;
                    }}
                    class="w-full flex items-center gap-2 px-3 py-2 text-left hover:bg-[var(--color-canvas-hover)] transition-colors text-white cursor-pointer border-none bg-transparent"
                  >
                    <div class="w-2 h-2 rounded-full shrink-0" style="background-color: {account.color}"></div>
                    <div class="flex flex-col min-w-0">
                      <span class="truncate">{account.name}</span>
                      <span class="text-[10px] text-[var(--color-text-secondary)] truncate">{account.email}</span>
                    </div>
                    {#if activeAccountId === account.id}
                      <Check class="w-3 h-3 text-blue-400 ml-auto" />
                    {/if}
                  </button>
                {/each}
              </div>
            </div>
          {/snippet}
        </Dropdown>
        <span class="text-[10px] text-[var(--color-text-secondary)] truncate">{activeAccount?.email || ''}</span>
      </div>
    </div>
    
    <!-- Compose Button: Just an Icon Button -->
    <button 
      onclick={onComposeClick}
      title="Compose Message (C)"
      class="p-2 rounded-lg hover:bg-[var(--color-canvas-hover)] text-[var(--color-text-secondary)] hover:text-white cursor-pointer transition-colors active:scale-95 shrink-0"
    >
      <PenSquare class="w-4 h-4" />
    </button>
  </div>

  <!-- Search -->
  <div class="px-3 py-3 shrink-0">
    <div class="relative">
      <Search class="w-3.5 h-3.5 text-[var(--color-text-secondary)] absolute left-2.5 top-2.5" />
      <input
        type="text"
        placeholder="Search mail..."
        bind:value={searchQuery}
        class="w-full bg-[var(--color-canvas-base)] text-[var(--color-text-primary)] text-xs rounded-lg pl-8 pr-4 py-2 outline-none border border-[var(--color-border-hairline)] focus:border-white/20 transition-all placeholder:text-[var(--color-text-secondary)]/40"
      />
    </div>
  </div>

  <!-- Nav Scroll Area -->
  <div class="flex-1 overflow-y-auto px-2 space-y-5 pb-2">

    <!-- Views Section Header -->
    <div>
      <div class="px-2.5 py-1 text-[10px] font-mono tracking-widest text-[var(--color-text-secondary)]/60 uppercase">
        Views
      </div>
      <div class="space-y-0.5 mt-1">
        {#each folders as folder}
          <button
            onclick={() => onSelectView(folder.id)}
            class="w-full flex items-center justify-between px-2.5 py-1.5 rounded-lg text-xs font-medium transition-all duration-200 ease-in-out hover:translate-x-1
              {currentView === folder.id
                ? 'bg-[var(--color-canvas-hover)] text-white'
                : 'text-[var(--color-text-primary)] hover:bg-[var(--color-canvas-hover)]/60'}"
          >
            <div class="flex items-center gap-2">
              <folder.icon class="w-4 h-4 {folder.color}" strokeWidth={1.5} />
              <span>{folder.label}</span>
            </div>
            {#if !hideCounts && (viewCounts[folder.id] ?? (folder.id === 'inbox' ? inboxCount : folder.id === 'unread' ? unreadCount : 0)) !== 0 && (viewCounts[folder.id] ?? (folder.id === 'inbox' ? inboxCount : folder.id === 'unread' ? unreadCount : 0)) !== '0'}
              <span in:scale={{ duration: 200, start: 0.8 }} class="text-[9px] px-1.5 py-0.5 rounded-full font-bold bg-[var(--color-canvas-hover)] text-[var(--color-text-secondary)] border border-[var(--color-border-hairline)]/40 shadow-sm">
                {viewCounts[folder.id] ?? (folder.id === 'inbox' ? inboxCount : unreadCount)}
              </span>
            {/if}
          </button>
        {/each}

        <!-- Categories Trigger -->
        <div>
          <button
            onclick={() => categoriesExpanded = !categoriesExpanded}
            class="w-full flex items-center justify-between px-2.5 py-1.5 rounded-lg text-xs font-medium text-[var(--color-text-primary)] hover:bg-[var(--color-canvas-hover)]/60 transition-all duration-200 ease-in-out"
          >
            <div class="flex items-center gap-2">
              <Folder class="w-4 h-4 text-teal-400" strokeWidth={1.5} />
              <span>Categories</span>
            </div>
            {#if categoriesExpanded}
              <ChevronDown class="w-3 h-3 text-[var(--color-text-secondary)]" />
            {:else}
              <ChevronRight class="w-3 h-3 text-[var(--color-text-secondary)]" />
            {/if}
          </button>

          {#if categoriesExpanded}
            <div class="pl-6 space-y-0.5 mt-0.5" transition:slide={{duration: 200}}>
              {#each ['Primary', 'Updates', 'Social', 'Promotions', 'Forums'] as cat}
                <button
                  onclick={() => onSelectView(`category-${cat}`)}
                  class="w-full text-left px-2 py-1 text-[11px] rounded transition-colors text-[var(--color-text-secondary)] hover:text-white hover:bg-[var(--color-canvas-hover)]/40"
                >
                  {cat}
                </button>
              {/each}
            </div>
          {/if}
        </div>

        <!-- Custom Views -->
        <div class="mt-3">
          <div class="px-2.5 py-1 text-[10px] font-mono tracking-widest text-[var(--color-text-secondary)]/60 uppercase">
            Custom Views
          </div>
          <div class="space-y-0.5 mt-1">
            {#each visibleCustomViews as view (view.id)}
              {@const ViewIcon = iconMapping[view.icon || ''] || Tag}
              <div class="group w-full flex items-center justify-between px-2.5 py-1.5 rounded-lg text-xs font-medium transition-all duration-200 ease-in-out {activeCustomViewId === view.id ? 'bg-[var(--color-canvas-hover)] text-white' : 'text-[var(--color-text-primary)] hover:bg-[var(--color-canvas-hover)]/60'}">
                <button
                  onclick={() => onSelectCustomView(view.id)}
                  oncontextmenu={(e) => { e.preventDefault(); openViewEditor(view.id, e.clientX, e.clientY); }}
                  aria-current={activeCustomViewId === view.id}
                  class="flex-1 flex items-center gap-2 text-left truncate cursor-pointer min-w-0"
                >
                  <ViewIcon class="w-3.5 h-3.5 shrink-0 text-[var(--color-text-secondary)]" strokeWidth={1.5} />
                  <span class="truncate">{view.name}</span>
                </button>
                <span class="flex items-center shrink-0 opacity-0 group-hover:opacity-100 focus-within:opacity-100">
                  <button
                    onclick={(e) => { const r = (e.currentTarget as HTMLElement).getBoundingClientRect(); openViewEditor(view.id, r.left - 224, r.bottom + 4); }}
                    title="Rename or change icon"
                    aria-label="Edit view {view.name}"
                    class="p-1 rounded hover:bg-white/10 text-neutral-500 hover:text-white transition-all cursor-pointer"
                  >
                    <PenSquare class="w-3 h-3" />
                  </button>
                  <button
                    onclick={() => onDeleteCustomView(view.id)}
                    title="Delete view"
                    aria-label="Delete view {view.name}"
                    class="p-1 rounded hover:bg-red-500/20 text-neutral-500 hover:text-red-400 transition-all cursor-pointer"
                  >
                    <X class="w-3 h-3" />
                  </button>
                </span>
              </div>
            {/each}
            {#if customViews.length > MAX_VISIBLE_VIEWS}
              <button
                onclick={() => (viewsExpanded = !viewsExpanded)}
                aria-expanded={viewsExpanded}
                class="w-full text-left px-2.5 py-1 text-[11px] rounded text-[var(--color-text-secondary)] hover:text-white hover:bg-[var(--color-canvas-hover)]/60 transition-colors cursor-pointer"
              >
                {viewsExpanded ? 'Show less' : `Show ${customViews.length - MAX_VISIBLE_VIEWS} more`}
              </button>
            {/if}
            <div class="flex items-center gap-1.5 px-1 pt-1">
              <input
                type="text"
                bind:value={newViewName}
                placeholder="Save current as…"
                aria-label="New custom view name"
                onkeydown={(e) => { if (e.key === 'Enter') handleSaveView(); }}
                class="flex-1 min-w-0 bg-transparent border border-[var(--color-border-hairline)]/50 rounded-md px-2 py-1 text-[11px] text-white outline-none placeholder:text-[var(--color-text-secondary)]/40 focus:border-white/20"
              />
              <button
                onclick={handleSaveView}
                title="Save current filters as a view"
                aria-label="Save current filters as a view"
                class="p-1.5 rounded-md hover:bg-[var(--color-canvas-hover)] text-[var(--color-text-secondary)] hover:text-white transition-colors cursor-pointer"
              >
                <Plus class="w-3.5 h-3.5" />
              </button>
            </div>
          </div>
        </div>
      </div>
    </div>

    <!-- Labels Section Header -->
    <div>
      <div class="px-2.5 py-1 text-[10px] font-mono tracking-widest text-[var(--color-text-secondary)]/60 uppercase">
        Labels
      </div>

      <div class="space-y-0.5 mt-1">
        {#each flattenedLabels as item}
          {@const style = getLabelStyle(item.name, $labelCustomizations)}
          {@const IconComponent = iconMapping[style.iconName] || Tag}
          
          <button
            onclick={() => onSelectView(`label-${item.name}`)}
            oncontextmenu={(e) => handleLabelContextMenu(item.name, e)}
            draggable="true"
            class="w-full flex items-center justify-between px-2.5 py-1.5 rounded-lg text-xs font-medium transition-all duration-200 ease-in-out group hover:translate-x-1
              {currentView === `label-${item.name}`
                ? 'bg-[var(--color-canvas-hover)] text-white'
                : 'text-[var(--color-text-primary)] hover:bg-[var(--color-canvas-hover)]/60'}"
            style="padding-left: {item.depth * 12 + 10}px"
          >
            <div class="flex items-center gap-2 min-w-0">
              {#if item.hasChildren}
                <!-- svelte-ignore a11y_click_events_have_key_events -->
                <!-- svelte-ignore a11y_no_static_element_interactions -->
                <span 
                  onclick={(e) => toggleLabelCollapse(item.name, e)}
                  class="p-0.5 rounded hover:bg-white/10 shrink-0 cursor-pointer"
                  role="button"
                  tabindex="-1"
                >
                  {#if item.isExpanded}
                    <ChevronDown class="w-3 h-3 text-[var(--color-text-secondary)]" />
                  {:else}
                    <ChevronRight class="w-3 h-3 text-[var(--color-text-secondary)]" />
                  {/if}
                </span>
              {:else}
                <span class="w-4 shrink-0"></span>
              {/if}
              <IconComponent class="w-3.5 h-3.5 shrink-0 {style.textColor}" strokeWidth={1.5} />
              <span class="truncate text-[var(--color-text-primary)]">{item.displayName}</span>
            </div>
            {#if !hideCounts && (viewCounts[`label-${item.name}`] ?? 0) !== 0 && (viewCounts[`label-${item.name}`] ?? 0) !== '0'}
              <span class="bg-[var(--color-canvas-hover)] text-[var(--color-text-secondary)] border border-[var(--color-border-hairline)]/40 text-[9px] px-1.5 py-0.5 rounded-full font-bold ml-auto">{viewCounts[`label-${item.name}`]}</span>
            {/if}
          </button>
        {/each}

        <!-- Add label trigger button -->
        <button
          onclick={() => isCreatingLabelOpen = true}
          class="w-full flex items-center gap-2 px-2.5 py-1.5 rounded-lg text-xs text-[var(--color-text-secondary)] hover:bg-[var(--color-canvas-hover)]/40 transition-colors cursor-pointer"
        >
          <span class="text-base leading-none -mt-0.5">+</span>
          <span>Add Label</span>
        </button>
      </div>
    </div>

  </div>

  <!-- Settings Footer -->
  <div class="p-3 bg-[var(--color-canvas-base)] flex flex-col gap-2 text-[var(--color-text-secondary)] border-t border-[var(--color-border-hairline)] shrink-0">
    <PomodoroWidget />
    <button 
      onclick={onOpenMailSettings}
      class="w-full flex items-center gap-2 px-2 py-1.5 rounded text-xs hover:bg-[var(--color-canvas-hover)]/60 transition-colors text-left cursor-pointer font-mono"
    >
      <Settings class="w-4 h-4" />
      <span>Settings</span>
    </button>
  </div>



  <!-- Add New Label Modal -->
  {#if isCreatingLabelOpen}
    <div 
      class="fixed inset-0 bg-black/40 flex items-center justify-center z-50 p-4 font-sans"
      role="presentation"
      onclick={() => isCreatingLabelOpen = false}
    >
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div 
        class="bg-[#1a1919] border border-white/10 w-full max-w-xs rounded-xl shadow-xl p-4"
        onclick={(e) => e.stopPropagation()}
        role="dialog"
        tabindex="-1"
      >
        <h4 class="text-xs font-bold text-white uppercase tracking-wider mb-2">Create New Label</h4>
        <input 
          type="text" 
          placeholder="Folder name (e.g. Design)..."
          bind:value={newLabelNameInput}
          onkeydown={(e) => e.key === 'Enter' && handleCreateLabel()}
          class="w-full bg-[var(--color-canvas-base)] text-white text-xs rounded-lg p-2.5 outline-none border border-white/10 focus:border-white/20 transition-all mb-2"
        />
        <select bind:value={newLabelParentInput} style="color-scheme: dark;" class="w-full bg-[var(--color-canvas-base)] text-[var(--color-text-secondary)] text-xs rounded-lg p-2.5 outline-none border border-white/10 focus:border-white/20 transition-all mb-3 cursor-pointer leading-normal">
          <option value="">No parent (Top level)</option>
          {#each flattenedLabels as l}
            <option value={l.name} class="py-1">{l.name}</option>
          {/each}
        </select>
        <div class="flex justify-end gap-1.5">
          <button onclick={() => isCreatingLabelOpen = false} class="px-3 py-1.5 text-[11px] text-[var(--color-text-secondary)] hover:text-white">Cancel</button>
          <button onclick={handleCreateLabel} class="px-3.5 py-1.5 bg-white text-black font-semibold rounded-lg text-[11px] hover:bg-neutral-200 transition-colors">Create</button>
        </div>
      </div>
    </div>
  {/if}

  <!-- Custom view editor menu -->
  {#if viewMenu}
    {@const ViewMenuIcon = iconMapping[viewEditIcon] || Tag}
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class="fixed inset-0 z-40"
      onclick={() => (viewMenu = null)}
      role="presentation"
    ></div>
    <div
      class="fixed bg-[#1a1919] border border-white/10 rounded-xl shadow-xl w-56 z-50 py-1.5 font-sans text-xs text-[var(--color-text-primary)]"
      style="left: {Math.max(8, Math.min(viewMenu.x, window.innerWidth - 232))}px; top: {Math.max(8, viewMenu.y)}px;"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => {
        if (e.key === 'Escape') viewMenu = null;
      }}
      role="menu"
      tabindex="-1"
    >
      <div class="px-3 py-1.5 border-b border-white/5 flex items-center gap-1.5 shrink-0">
        <button
          onclick={() => (showViewIcons = !showViewIcons)}
          aria-label="Choose view icon"
          class="p-1 rounded bg-[#1c1b1b] border border-white/10 text-[var(--color-text-secondary)] hover:text-white transition-colors cursor-pointer shrink-0"
        >
          <ViewMenuIcon class="w-3.5 h-3.5" />
        </button>
        <input
          type="text"
          bind:this={viewNameInput}
          bind:value={viewEditName}
          onkeydown={(e) => e.key === 'Enter' && saveViewEditor(true)}
          onblur={() => saveViewEditor(false)}
          class="w-full bg-transparent border-none text-xs text-white outline-none focus:ring-0 px-0.5 py-0.5"
          placeholder="View name"
          aria-label="View name"
        />
      </div>
      {#if showViewIcons}
        <div class="p-2 grid grid-cols-6 gap-1 max-h-32 overflow-y-auto">
          {#each Object.keys(iconMapping) as iconKey}
            {@const IconComponent = iconMapping[iconKey]}
            <button
              onclick={() => { viewEditIcon = iconKey; showViewIcons = false; saveViewEditor(false); }}
              aria-label="Use {iconKey} icon"
              class="p-1 rounded hover:bg-[var(--color-canvas-hover)] text-[var(--color-text-secondary)] hover:text-white transition-colors cursor-pointer flex items-center justify-center border-none bg-transparent"
            >
              <IconComponent class="w-3.5 h-3.5" strokeWidth={1.5} />
            </button>
          {/each}
        </div>
      {/if}
      <button
        onclick={() => {
          onDeleteCustomView(viewMenu!.id);
          viewMenu = null;
        }}
        class="w-full px-3 py-2 text-left hover:bg-red-500/10 text-red-400 flex items-center gap-2 cursor-pointer transition-colors border-t border-white/5 mt-1 border-none bg-transparent"
      >
        <Trash2 class="w-3.5 h-3.5" />
        <span>Delete view</span>
      </button>
    </div>
  {/if}

  <!-- Label customization context menu -->
  {#if contextMenu}
    {@const EditMenuIcon = iconMapping[editIcon] || Tag}
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div 
      class="fixed bg-[#1a1919] border border-white/10 rounded-xl shadow-xl w-56 z-50 py-1.5 font-sans text-xs text-[var(--color-text-primary)]"
      style="left: {contextMenu.x}px; top: {contextMenu.y}px;"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => {
        if (e.key === 'Escape') contextMenu = null;
      }}
      role="menu"
      tabindex="-1"
    >
      <div class="px-3 py-1.5 border-b border-white/5 flex items-center gap-1.5 shrink-0">
        <button
          onclick={() => {
            showIconsDropdown = !showIconsDropdown;
            showColorsDropdown = false;
            showNestingDropdown = false;
          }}
          class="p-1 rounded bg-[#1c1b1b] border border-white/10 text-[var(--color-text-secondary)] hover:text-white transition-colors cursor-pointer shrink-0"
        >
          <EditMenuIcon class="w-3.5 h-3.5 {colorConfigs[editColor]?.text || 'text-white'}" />
        </button>
        <input
          type="text"
          bind:this={labelNameInput}
          bind:value={editName}
          onkeydown={(e) => e.key === 'Enter' && saveLabelCustomization(true)}
          onblur={() => saveLabelCustomization(false)}
          class="w-full bg-transparent border-none text-xs text-white outline-none focus:ring-0 px-0.5 py-0.5"
          placeholder="Label name"
          aria-label="Label name"
        />
      </div>

      <!-- Icon Select Dropdown -->
      {#if showIconsDropdown}
        <div class="p-2 border-b border-white/5 grid grid-cols-6 gap-1 max-h-32 overflow-y-auto">
          {#each Object.keys(iconMapping) as iconKey}
            {@const IconComponent = iconMapping[iconKey]}
            <button
              onclick={() => { editIcon = iconKey; showIconsDropdown = false; saveLabelCustomization(false); }}
              class="p-1 rounded hover:bg-[var(--color-canvas-hover)] text-[var(--color-text-secondary)] hover:text-white transition-colors cursor-pointer flex items-center justify-center border-none bg-transparent"
            >
              <IconComponent class="w-3.5 h-3.5" strokeWidth={1.5} />
            </button>
          {/each}
        </div>
      {/if}

      <!-- Color Select Trigger -->
      <button
        onclick={() => {
          showColorsDropdown = !showColorsDropdown;
          showIconsDropdown = false;
          showNestingDropdown = false;
        }}
        class="w-full px-3 py-2 text-left hover:bg-[var(--color-canvas-hover)] flex items-center gap-2 cursor-pointer transition-colors border-none bg-transparent"
      >
        <span class="w-2.5 h-2.5 rounded-full shrink-0 {colorConfigs[editColor]?.dot || 'bg-white'}"></span>
        <span>Change Label Color</span>
      </button>

      {#if showColorsDropdown}
        <div class="px-3 py-1.5 border-b border-white/5 flex flex-wrap gap-1.5 justify-center">
          {#each Object.keys(colorConfigs) as colorKey}
            <button
              onclick={() => { editColor = colorKey; showColorsDropdown = false; saveLabelCustomization(false); }}
              aria-label="Use {colorKey} color"
              class="w-5 h-5 rounded-full {colorConfigs[colorKey].dot} cursor-pointer transition-transform hover:scale-110 border-none"
              style="box-shadow: {editColor === colorKey ? '0 0 6px rgba(255,255,255,0.6)' : 'none'}"
            ></button>
          {/each}
        </div>
      {/if}

      <!-- Parent Select Trigger -->
      <button
        onclick={() => {
          showNestingDropdown = !showNestingDropdown;
          showColorsDropdown = false;
          showIconsDropdown = false;
        }}
        class="w-full px-3 py-2 text-left hover:bg-[var(--color-canvas-hover)] flex items-center gap-2 cursor-pointer transition-colors border-none bg-transparent"
      >
        <Folder class="w-3.5 h-3.5 text-[var(--color-text-secondary)]" strokeWidth={1.5} />
        <span>Nest under...</span>
      </button>

      {#if showNestingDropdown}
        <div class="p-2 border-b border-white/5 flex flex-col gap-1 max-h-40 overflow-y-auto">
          <button onclick={() => { editParent = ''; showNestingDropdown = false; saveLabelCustomization(false); }} class="w-full block shrink-0 text-left text-xs px-2 py-1.5 hover:bg-white/10 rounded border-none bg-transparent {editParent === '' ? 'text-blue-400' : 'text-white'}">Top level</button>
          {#each flattenedLabels.filter(l => l.name !== contextMenu?.label && !l.name.startsWith((contextMenu?.label || '') + '/')) as l}
            <button onclick={() => { editParent = l.name; showNestingDropdown = false; saveLabelCustomization(false); }} class="w-full block shrink-0 text-left text-xs px-2 py-1.5 hover:bg-white/10 rounded truncate border-none bg-transparent {editParent === l.name ? 'text-blue-400' : 'text-white'}">
              {l.name}
            </button>
          {/each}
        </div>
      {/if}

      <!-- Delete trigger -->
      <button
        onclick={() => {
          onDeleteLabel(contextMenu!.label);
          contextMenu = null;
        }}
        class="w-full px-3 py-2 text-left hover:bg-red-500/10 text-red-400 flex items-center gap-2 cursor-pointer transition-colors border-t border-white/5 mt-1 border-none bg-transparent"
      >
        <Trash2 class="w-3.5 h-3.5" />
        <span>Delete Folder</span>
      </button>
    </div>
  {/if}

</aside>
