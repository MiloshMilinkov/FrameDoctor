<script lang="ts">
  import { onMount } from "svelte";
  import { api, message } from "../lib/api";
  import type { CheckResult, Status } from "../lib/types";
  import StatusMark from "../components/StatusMark.svelte";

  let results = $state<CheckResult[]>([]);
  let running = $state(false);
  let ranAt = $state<Date | null>(null);
  let error = $state("");
  let open = $state<Record<string, boolean>>({});
  let busy = $state("");
  let done = $state<Record<string, string>>({});

  const order: Status[] = ["Warn", "Error", "Info", "Manual", "Ok"];
  const groupName: Record<Status, string> = {
    Warn: "Costing you performance",
    Error: "Couldn't check",
    Info: "Worth knowing",
    Manual: "Check these yourself",
    Ok: "Fine",
  };
  const groups = $derived(order.map((s) => ({ status: s, items: results.filter((r) => r.status === s) })).filter((g) => g.items.length));
  const count = (s: Status) => results.filter((r) => r.status === s).length;

  async function run() {
    running = true;
    error = "";
    try {
      results = await api.runHealthCheck();
      ranAt = new Date();
      for (const r of results) if (r.status === "Warn" && open[r.id] === undefined) open[r.id] = true;
    } catch (e) {
      error = message(e);
    } finally {
      running = false;
    }
  }

  async function fix(r: CheckResult, index: number) {
    busy = r.id;
    try {
      const change = await api.applyFix(r.id, index);
      done[r.id] = `Done: ${change.title}. You can undo it on the Changes page.`;
      const fresh = await api.runHealthCheck();
      results = fresh;
    } catch (e) {
      done[r.id] = `Not changed: ${message(e)}`;
    } finally {
      busy = "";
    }
  }

  onMount(run);
</script>

<section>
  <div class="page-head">
    <div>
      <h1>Health Check</h1>
      {#if results.length}
        <p>
          {count("Warn")} costing performance, {count("Info") + count("Manual")} worth a look, {count("Ok")} fine.
          {#if ranAt}Checked at {ranAt.toLocaleTimeString(undefined, { timeStyle: "short" })}.{/if}
        </p>
      {:else}
        <p>Looks for settings that quietly cost frames: refresh rate, RAM speed, GPU choice, storage and more.</p>
      {/if}
    </div>
    <button class="primary" onclick={run} disabled={running}>{running ? "Checking…" : "Check again"}</button>
  </div>

  {#if error}
    <p class="error">Health Check didn't finish: {error}</p>
  {/if}

  {#if running && !results.length}
    <p class="muted">Reading your displays, memory, GPU and game libraries…</p>
  {/if}

  {#each groups as group (group.status)}
    <h2 class="group">{groupName[group.status]}</h2>
    <ul class="rows">
      {#each group.items as r (r.id)}
        <li class="row status-{r.status}">
          <button class="row-head" aria-expanded={!!open[r.id]} onclick={() => (open[r.id] = !open[r.id])}>
            <StatusMark status={r.status} />
            <span class="title">{r.title}</span>
            <span class="summary">{r.summary}</span>
          </button>
          {#if open[r.id]}
            <div class="detail">
              {#if r.why}<p>{r.why}</p>{/if}
              {#if r.evidence.length}
                <ul class="evidence">
                  {#each r.evidence as line, i (i)}<li>{line}</li>{/each}
                </ul>
              {/if}
              {#each r.actions as action, i (i)}
                {#if action.kind === "Fix"}
                  <button class="primary" disabled={busy === r.id} onclick={() => fix(r, i)}>{busy === r.id ? "Changing…" : action.label}</button>
                {:else}
                  <div class="steps"><h3>How to fix it</h3><p>{action.text}</p></div>
                {/if}
              {/each}
              {#if done[r.id]}<p class="done">{done[r.id]}</p>{/if}
            </div>
          {/if}
        </li>
      {/each}
    </ul>
  {/each}
</section>

<style>
  .group {
    margin: 22px 0 8px;
  }
  .rows {
    list-style: none;
    margin: 0;
    padding: 0;
    background: var(--surface);
    border: 1px solid var(--rule);
    border-radius: 6px;
  }
  .row + .row {
    border-top: 1px solid var(--rule);
  }
  .row-head {
    display: grid;
    grid-template-columns: 26px minmax(160px, 0.9fr) 2fr;
    gap: 12px;
    align-items: start;
    width: 100%;
    text-align: left;
    padding: 11px 14px;
    background: none;
    border: 0;
  }
  .row-head:hover {
    background: #f8fafb;
  }
  .title {
    font-weight: 600;
  }
  .summary {
    color: var(--ink-soft);
  }
  .detail {
    display: grid;
    gap: 10px;
    justify-items: start;
    padding: 0 14px 14px 52px;
  }
  .evidence {
    margin: 0;
    padding-left: 18px;
    font-family: var(--display);
    font-size: 13px;
    color: var(--ink-soft);
  }
  .steps {
    border-left: 3px solid var(--rule-strong);
    padding: 2px 0 2px 12px;
    white-space: pre-line;
  }
  .steps h3 {
    margin-bottom: 2px;
  }
  .done {
    color: var(--ok);
  }
  .error {
    color: var(--error);
  }
  .status-Warn .title {
    color: var(--warn);
  }
  @media (max-width: 720px) {
    .row-head {
      grid-template-columns: 26px 1fr;
    }
    .summary {
      grid-column: 2;
    }
    .detail {
      padding-left: 14px;
    }
  }
</style>
