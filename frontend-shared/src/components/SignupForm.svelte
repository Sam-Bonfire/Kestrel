<script lang="ts">
  import { onMount } from 'svelte';
  import { createFormsClient } from '../forms/index.js';
  import { buildSignupFields, MAX_ATTACHMENT_BYTES } from '../forms/fields.js';
  import { loadTurnstile, type TurnstileApi } from '../forms/turnstile.js';

  interface SignupFormProps {
    app: 'landing' | 'mail' | 'calendar';
    form: string;
    endpoint: string;
    token?: string;
    variant?: 'email' | 'application';
    turnstileSiteKey?: string;
    heading?: string;
    blurb?: string;
    submitLabel?: string;
    accept?: string;
  }

  let {
    app,
    form,
    endpoint,
    token = '',
    variant = 'email',
    turnstileSiteKey = '',
    heading = '',
    blurb = '',
    submitLabel = 'Request access',
    accept = '.pdf,.png,.jpg,.jpeg',
  }: SignupFormProps = $props();

  // An unconfigured deployment renders nothing at all: no empty box, no request.
  let enabled = $derived(endpoint.trim() !== '');

  let email = $state('');
  let name = $state('');
  let message = $state('');
  let attachment = $state<File | null>(null);
  let honeypot = $state('');
  let turnstileToken = $state('');
  let status = $state<'idle' | 'sending' | 'sent' | 'error'>('idle');
  let error = $state('');

  let formEl: HTMLFormElement | undefined = $state();
  let turnstileEl: HTMLDivElement | undefined = $state();

  onMount(() => {
    const container = turnstileEl;
    if (!turnstileSiteKey || !container) return;

    let api: TurnstileApi | null = null;
    let widgetId = '';

    loadTurnstile()
      .then((loaded) => {
        api = loaded;
        widgetId = loaded.render(container, {
          sitekey: turnstileSiteKey,
          callback: (value) => {
            turnstileToken = value;
          },
        });
      })
      .catch((cause: unknown) => {
        status = 'error';
        error = cause instanceof Error ? cause.message : 'Security check failed to load';
      });

    return () => {
      if (api && widgetId) api.remove(widgetId);
    };
  });

  async function submit(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (status === 'sending') return;
    if (formEl && !formEl.checkValidity()) {
      formEl.reportValidity?.();
      return;
    }

    status = 'sending';
    error = '';

    try {
      const fields = await buildSignupFields({ email, name, message, attachment });
      fields._hp = honeypot;

      const result = await createFormsClient({ endpoint, token }).submit({
        app,
        form,
        fields,
        meta: {
          // shortcut: Turnstile tokens expire after ~5 minutes; a stale form
          // needs a reload, the receiver rejects the expired token.
          turnstile: turnstileToken || undefined,
          userAgent: navigator.userAgent,
          locale: navigator.language,
        },
      });

      if (result.status === 'sent') {
        status = 'sent';
        return;
      }
      status = 'error';
      error =
        result.status === 'disabled'
          ? 'This form is not configured on this deployment.'
          : result.error;
    } catch (cause) {
      status = 'error';
      error = cause instanceof Error ? cause.message : 'Could not send the form';
    }
  }
</script>

{#if enabled}
  <form
    bind:this={formEl}
    onsubmit={submit}
    class="grid max-w-lg gap-3 text-sm text-[var(--k-fg,inherit)]"
  >
    {#if heading}<h3 class="m-0 text-lg">{heading}</h3>{/if}
    {#if blurb}<p class="m-0 opacity-80">{blurb}</p>{/if}

    {#if status === 'sent'}
      <p class="m-0" role="status">Thanks &mdash; your message is on its way.</p>
    {:else}
      <div class="flex flex-wrap gap-3">
        <label class="grid flex-[1_1_12rem] gap-1">
          <span class="text-xs opacity-80">Email</span>
          <input
            type="email"
            name="email"
            required
            autocomplete="email"
            bind:value={email}
            disabled={status === 'sending'}
            class="rounded-md border border-current/25 bg-current/6 px-2.5 py-2 [font:inherit] text-inherit"
          />
        </label>

        {#if variant === 'application'}
          <label class="grid flex-[1_1_12rem] gap-1">
            <span class="text-xs opacity-80">Name</span>
            <input
              type="text"
              name="name"
              autocomplete="name"
              bind:value={name}
              disabled={status === 'sending'}
              class="rounded-md border border-current/25 bg-current/6 px-2.5 py-2 [font:inherit] text-inherit"
            />
          </label>
        {/if}
      </div>

      {#if variant === 'application'}
        <label class="grid gap-1">
          <span class="text-xs opacity-80">What are you building, and with which provider?</span>
          <textarea
            name="message"
            rows="4"
            bind:value={message}
            disabled={status === 'sending'}
            class="rounded-md border border-current/25 bg-current/6 px-2.5 py-2 [font:inherit] text-inherit"
          ></textarea>
        </label>

        <label class="grid gap-1">
          <span class="text-xs opacity-80">Attachment (optional, max 2 MB)</span>
          <input
            type="file"
            name="attachment"
            {accept}
            onchange={(event) => (attachment = event.currentTarget.files?.[0] ?? null)}
            disabled={status === 'sending'}
            class="rounded-md border border-current/25 bg-current/6 px-2.5 py-2 [font:inherit] text-inherit"
          />
        </label>
      {/if}

      <!-- Honeypot: hidden from people, filled by naive bots. -->
      <div class="sr-only" aria-hidden="true">
        <label class="grid gap-1">
          <span class="text-xs opacity-80">Company website</span>
          <input type="text" name="_hp" tabindex="-1" autocomplete="off" bind:value={honeypot} />
        </label>
      </div>

      {#if turnstileSiteKey}
        <div bind:this={turnstileEl}></div>
      {/if}

      {#if status === 'error'}
        <p class="m-0 text-red-400" role="alert">{error}</p>
      {/if}

      <button
        type="submit"
        disabled={status === 'sending'}
        class="cursor-pointer justify-self-start rounded-md border-0 bg-[var(--k-accent,#f5b942)] px-3.5 py-2 [font:inherit] font-semibold text-[#111] disabled:cursor-progress disabled:opacity-60"
      >
        {status === 'sending' ? 'Sending…' : submitLabel}
      </button>
      <p class="m-0 text-[0.6875rem] opacity-60">
        We only use this to reply.{#if variant === 'application'}
          Max {MAX_ATTACHMENT_BYTES / 1024 / 1024} MB per file.{/if}
      </p>
    {/if}
  </form>
{/if}
