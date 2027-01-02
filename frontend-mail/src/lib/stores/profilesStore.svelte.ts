export type AccountScope =
  | { kind: 'all' }
  | { kind: 'selected'; accountIds: string[] };

export type Profile = {
  id: string;
  name: string;
  scope: AccountScope;
};

type LegacyProfile = {
  id?: unknown;
  name?: unknown;
  scope?: unknown;
  accountIds?: unknown;
};

const STORAGE_KEY = 'kestrel:mail:profiles';

function normalizeScope(raw: LegacyProfile): AccountScope {
  if (raw.scope && typeof raw.scope === 'object') {
    const scopeObj = raw.scope as { kind?: unknown; accountIds?: unknown };
    if (scopeObj.kind === 'all') {
      return { kind: 'all' };
    }
    if (scopeObj.kind === 'selected' && Array.isArray(scopeObj.accountIds)) {
      const ids = scopeObj.accountIds.filter((id): id is string => typeof id === 'string');
      return ids.length > 0 ? { kind: 'selected', accountIds: ids } : { kind: 'all' };
    }
  }
  if (Array.isArray(raw.accountIds)) {
    const ids = raw.accountIds.filter((id): id is string => typeof id === 'string');
    if (ids.length === 0 || ids.includes('all')) {
      return { kind: 'all' };
    }
    return { kind: 'selected', accountIds: ids };
  }
  return { kind: 'all' };
}

function normalizeProfile(raw: unknown): Profile | null {
  if (!raw || typeof raw !== 'object') return null;
  const candidate = raw as LegacyProfile;
  if (typeof candidate.id !== 'string' || typeof candidate.name !== 'string') {
    return null;
  }
  return {
    id: candidate.id,
    name: candidate.name,
    scope: normalizeScope(candidate),
  };
}

export function formatProfileScope(scope: AccountScope): string {
  if (scope.kind === 'all') return 'All accounts';
  const count = scope.accountIds.length;
  return `${count} account${count === 1 ? '' : 's'}`;
}

export function scopeIncludesAccount(scope: AccountScope, accountId: string): boolean {
  return scope.kind === 'all' || scope.accountIds.includes(accountId);
}

export const profilesStore = $state({
  profiles: [] as Profile[],
  activeProfileId: 'default' as string,
  loaded: false,

  init() {
    if (typeof localStorage !== 'undefined') {
      const savedStr = localStorage.getItem(STORAGE_KEY);
      if (savedStr) {
        try {
          const saved = JSON.parse(savedStr) as { profiles?: unknown; activeProfileId?: unknown };
          if (Array.isArray(saved.profiles)) {
            const migrated = saved.profiles
              .map(normalizeProfile)
              .filter((p): p is Profile => p !== null);
            if (migrated.length > 0) {
              this.profiles = migrated;
              this.activeProfileId =
                typeof saved.activeProfileId === 'string' &&
                migrated.some((p) => p.id === saved.activeProfileId)
                  ? saved.activeProfileId
                  : migrated[0].id;
            }
          }
        } catch (e) {
          console.error('Failed to parse profiles from localStorage', e);
        }
      }
    }

    if (this.profiles.length === 0) {
      this.profiles = [{ id: 'default', name: 'All Accounts', scope: { kind: 'all' } }];
      this.activeProfileId = 'default';
    }
    this.loaded = true;
  },

  persist() {
    if (!this.loaded) return;
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem(
        STORAGE_KEY,
        JSON.stringify({
          profiles: $state.snapshot(this.profiles),
          activeProfileId: this.activeProfileId,
        }),
      );
    }
  },

  addProfile(name: string, scope: AccountScope) {
    const newProfile: Profile = { id: crypto.randomUUID(), name, scope };
    this.profiles.push(newProfile);
    this.activeProfileId = newProfile.id;
    this.persist();
  },

  updateProfile(id: string, name: string, scope: AccountScope) {
    const profile = this.profiles.find((p) => p.id === id);
    if (profile) {
      profile.name = name;
      profile.scope = scope;
      this.persist();
    }
  },

  deleteProfile(id: string) {
    if (id === 'default') return;
    this.profiles = this.profiles.filter((p) => p.id !== id);
    if (this.activeProfileId === id) {
      this.activeProfileId = 'default';
    }
    this.persist();
  },

  setActiveProfile(id: string) {
    if (this.profiles.some((p) => p.id === id)) {
      this.activeProfileId = id;
      this.persist();
    }
  },

  getActiveProfile(): Profile {
    return this.profiles.find((p) => p.id === this.activeProfileId) || this.profiles[0];
  },
});
