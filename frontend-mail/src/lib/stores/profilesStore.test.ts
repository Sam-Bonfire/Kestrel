import { describe, it, expect, beforeEach, vi } from 'vitest';
import {
  formatProfileScope,
  profilesStore,
  scopeIncludesAccount,
} from './profilesStore.svelte.js';

describe('profilesStore', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    profilesStore.profiles = [];
    profilesStore.activeProfileId = 'default';
    profilesStore.loaded = false;
    localStorage.clear();
  });

  it('initializes with default all-accounts profile if none saved', () => {
    profilesStore.init();
    expect(profilesStore.profiles).toHaveLength(1);
    expect(profilesStore.profiles[0]).toEqual({
      id: 'default',
      name: 'All Accounts',
      scope: { kind: 'all' },
    });
    expect(profilesStore.activeProfileId).toBe('default');
    expect(profilesStore.loaded).toBe(true);
  });

  it('migrates legacy accountIds sentinel and arrays from localStorage', () => {
    localStorage.setItem(
      'kestrel:mail:profiles',
      JSON.stringify({
        profiles: [
          { id: 'all-legacy', name: 'Everything', accountIds: ['all'] },
          { id: 'work', name: 'Work', accountIds: ['a1', 'a2'] },
        ],
        activeProfileId: 'work',
      }),
    );
    profilesStore.init();
    expect(profilesStore.profiles).toEqual([
      { id: 'all-legacy', name: 'Everything', scope: { kind: 'all' } },
      { id: 'work', name: 'Work', scope: { kind: 'selected', accountIds: ['a1', 'a2'] } },
    ]);
    expect(profilesStore.activeProfileId).toBe('work');
  });

  it('adds a profile with explicit scope and formats labels', () => {
    profilesStore.loaded = true;
    profilesStore.addProfile('Personal', { kind: 'selected', accountIds: ['a2'] });
    expect(profilesStore.profiles).toHaveLength(1);
    expect(profilesStore.profiles[0].name).toBe('Personal');
    expect(profilesStore.activeProfileId).toBe(profilesStore.profiles[0].id);
    expect(formatProfileScope({ kind: 'all' })).toBe('All accounts');
    expect(formatProfileScope({ kind: 'selected', accountIds: ['a2'] })).toBe('1 account');
    expect(formatProfileScope({ kind: 'selected', accountIds: ['a1', 'a2'] })).toBe('2 accounts');
    expect(scopeIncludesAccount({ kind: 'all' }, 'any')).toBe(true);
    expect(scopeIncludesAccount({ kind: 'selected', accountIds: ['a2'] }, 'a1')).toBe(false);
  });
});
