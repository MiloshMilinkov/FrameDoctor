<script lang="ts">
  import { onMount } from "svelte";
  import { dismissNotice, live, startLive } from "./lib/live.svelte";
  import Health from "./pages/Health.svelte";
  import Session from "./pages/Session.svelte";
  import Stutter from "./pages/Stutter.svelte";
  import Changes from "./pages/Changes.svelte";

  const pages = [
    { id: "health", name: "Health Check", hint: "Settings that cost frames" },
    { id: "session", name: "Session Mode", hint: "Prepare the PC while you play" },
    { id: "stutter", name: "Stutter Detective", hint: "Frame times and their causes" },
    { id: "changes", name: "Changes", hint: "Everything FrameDoctor changed" },
  ] as const;
  type PageId = (typeof pages)[number]["id"];
  let current = $state<PageId>("health");

  onMount(() => {
    startLive();
  });
</script>

<div class="shell">
  <nav aria-label="FrameDoctor">
    <div class="brand">
      <svg viewBox="0 0 64 32" width="44" height="22" aria-hidden="true">
        <polyline points="2,22 18,22 22,22 26,6 31,29 35,15 39,22 62,22" fill="none" stroke="currentColor" stroke-width="3" stroke-linejoin="round" stroke-linecap="round" />
      </svg>
      <span>FrameDoctor</span>
    </div>
    {#each pages as page (page.id)}
      <button class="nav-item" class:active={current === page.id} aria-current={current === page.id ? "page" : undefined} onclick={() => (current = page.id)}>
        <span class="nav-name">{page.name}</span>
        <span class="nav-hint">{page.hint}</span>
      </button>
    {/each}
    <div class="status" aria-live="polite">
      {#if live.session}
        <span class="dot" class:on={live.session.in_focus} class:away={!live.session.in_focus}></span>PC prepared for <strong>{live.session.game}</strong>{live.session.in_focus ? "" : " (in the background)"}
      {:else if live.recording}
        <span class="dot rec"></span>Recording {live.recording.game}
      {:else}
        <span class="dot"></span>Waiting for a game
      {/if}
    </div>
  </nav>
  <main>
    {#each live.notices as notice, i (i)}
      <div class="notice" role="status">
        <p>{notice}</p>
        <button class="dismiss" onclick={() => dismissNotice(i)} aria-label="Dismiss">Dismiss</button>
      </div>
    {/each}
    {#if current === "health"}
      <Health />
    {:else if current === "session"}
      <Session />
    {:else if current === "stutter"}
      <Stutter />
    {:else}
      <Changes />
    {/if}
  </main>
</div>

<style>
  .shell {
    display: grid;
    grid-template-columns: 216px 1fr;
    height: 100vh;
  }
  nav {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 18px 10px 14px;
    background: var(--ink);
    color: #dfe6ee;
  }
  .brand {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 0 8px 20px;
    font-family: var(--display);
    font-size: 19px;
    font-weight: 600;
    color: #fff;
  }
  .brand svg {
    color: #f08a84;
  }
  .nav-item {
    display: grid;
    text-align: left;
    padding: 8px 10px;
    border: 0;
    border-left: 3px solid transparent;
    border-radius: 0 4px 4px 0;
    background: transparent;
  }
  .nav-item:hover {
    background: #26324a;
  }
  .nav-item.active {
    background: #2c3a54;
    border-left-color: #f08a84;
  }
  .nav-name {
    font-weight: 600;
    color: #fff;
  }
  .nav-hint {
    font-size: 12px;
    color: #9fb0c4;
  }
  .status {
    margin-top: auto;
    padding: 10px;
    font-size: 12.5px;
    color: #b8c6d6;
    line-height: 1.4;
  }
  .status strong {
    color: #fff;
  }
  .dot {
    display: inline-block;
    width: 8px;
    height: 8px;
    border-radius: 50%;
    margin-right: 7px;
    background: #5b6b7f;
  }
  .dot.on {
    background: #49c3a3;
  }
  .dot.away {
    background: #e0a24a;
  }
  .dot.rec {
    background: #f08a84;
  }
  main {
    padding: 26px 32px 40px;
    overflow: auto;
  }
  .notice {
    display: flex;
    gap: 16px;
    align-items: flex-start;
    justify-content: space-between;
    padding: 10px 14px;
    margin-bottom: 14px;
    background: #fff8ec;
    border: 1px solid #ecd2a6;
    border-left: 4px solid var(--warn);
    border-radius: 4px;
  }
  .dismiss {
    border: 0;
    background: none;
    color: var(--ink-soft);
    text-decoration: underline;
    padding: 0;
  }
  @media (max-width: 720px) {
    .shell {
      grid-template-columns: 1fr;
      grid-template-rows: auto 1fr;
      height: auto;
      min-height: 100vh;
    }
    nav {
      flex-direction: row;
      flex-wrap: wrap;
    }
    .nav-hint,
    .status {
      display: none;
    }
    main {
      padding: 18px;
    }
  }
</style>
