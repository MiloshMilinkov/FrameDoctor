<script lang="ts">
  import { onMount } from "svelte";
  import { api, message } from "../lib/api";
  import { formatWhen } from "../lib/live.svelte";
  import type { Change } from "../lib/types";

  let changes = $state<Change[]>([]);
  let error = $state("");
  let busy = $state(0);
  let conflict = $state<Record<number, string>>({});
  let result = $state<Record<number, string>>({});

  async function load() {
    try {
      changes = await api.listChanges();
    } catch (e) {
      error = message(e);
    }
  }

  const sourceText = (c: Change) =>
    c.source.kind === "Health" ? "Health Check" : c.source.kind === "Session" ? `Session for ${c.source.game}` : "FrameDoctor setting";

  const statusText: Record<string, string> = {
    Pending: "Not confirmed",
    Applied: "In effect",
    Undone: "Undone",
    Restored: "Put back after the game",
    Failed: "Failed",
  };

  // Session changes put themselves back; only lasting changes get an Undo button.
  const undoable = (c: Change) => c.status.kind === "Applied" && c.source.kind !== "Session";

  async function undo(c: Change, force: boolean) {
    busy = c.id;
    try {
      const outcome = await api.undoChange(c.id, force);
      if (outcome.kind === "Conflict") {
        conflict[c.id] = "This setting was changed by something else since FrameDoctor changed it.";
      } else {
        delete conflict[c.id];
        result[c.id] = "Undone.";
        await load();
      }
    } catch (e) {
      result[c.id] = `Not undone: ${message(e)}`;
    } finally {
      busy = 0;
    }
  }

  onMount(load);
</script>

<section>
  <div class="page-head">
    <div>
      <h1>Changes</h1>
      <p>Every change FrameDoctor made, newest first. Lasting fixes can be undone here; session changes put themselves back when the game closes.</p>
    </div>
  </div>
  {#if error}<p class="error">{error}</p>{/if}
  {#if !changes.length && !error}
    <p class="muted">Nothing changed yet. Fixes from Health Check and Session Mode will be listed here.</p>
  {:else}
    <ul class="list">
      {#each changes as c (c.id)}
        <li>
          <div class="what">
            <strong>{c.title}</strong>
            <span class="muted">{sourceText(c)}, {formatWhen(c.time)}</span>
            {#if c.status.kind === "Failed"}<span class="error">{c.status.error}</span>{/if}
            {#if conflict[c.id]}
              <span class="conflict">{conflict[c.id]}
                <button class="secondary" onclick={() => undo(c, true)} disabled={busy === c.id}>Undo anyway</button></span>
            {/if}
            {#if result[c.id]}<span class="muted">{result[c.id]}</span>{/if}
          </div>
          <span class="state {c.status.kind}">{statusText[c.status.kind]}</span>
          <div class="act">
            {#if undoable(c)}
              <button class="secondary" onclick={() => undo(c, false)} disabled={busy === c.id}>{busy === c.id ? "Undoing…" : "Undo"}</button>
            {/if}
          </div>
        </li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  .list {
    list-style: none;
    margin: 0;
    padding: 0;
    background: var(--surface);
    border: 1px solid var(--rule);
    border-radius: 6px;
  }
  li {
    display: grid;
    grid-template-columns: 1fr 170px 90px;
    gap: 14px;
    align-items: center;
    padding: 11px 14px;
  }
  li + li {
    border-top: 1px solid var(--rule);
  }
  .what {
    display: grid;
    gap: 2px;
  }
  .state {
    font-size: 13px;
  }
  .state.Applied {
    color: var(--ok);
    font-weight: 600;
  }
  .state.Failed {
    color: var(--error);
  }
  .act {
    text-align: right;
  }
  .conflict {
    display: flex;
    gap: 10px;
    align-items: center;
    color: var(--warn);
  }
  .error {
    color: var(--error);
  }
  @media (max-width: 720px) {
    li {
      grid-template-columns: 1fr;
    }
    .act {
      text-align: left;
    }
  }
</style>
