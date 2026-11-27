<script lang="ts">
  import { onMount } from "svelte";
  import { api, message } from "../lib/api";
  import { formatDuration, formatWhen, live, refreshLive } from "../lib/live.svelte";
  import type { CauseKind, CheckResult, RecordingPermission, SessionRecord, SessionSummary } from "../lib/types";
  import StutterChart from "../components/StutterChart.svelte";

  let sessions = $state<SessionSummary[]>([]);
  let record = $state<SessionRecord | null>(null);
  let checks = $state<CheckResult[]>([]);
  let selected = $state(-1);
  let permission = $state<RecordingPermission | null>(null);
  let needsPermission = $state(false);
  let status = $state("");
  let busy = $state(false);

  const causeName: Record<CauseKind, string> = {
    WindowsUpdate: "Windows Update",
    Antivirus: "Antivirus scan",
    Sync: "Cloud sync",
    Indexer: "Search indexing",
    OtherProcess: "Another app",
    MemoryPressure: "Low memory",
    GameItself: "The game itself",
    NoneFound: "No outside cause found",
  };

  async function loadList(openNewest = false) {
    sessions = await api.listSessions();
    if ((openNewest || !record) && sessions.length) await open(sessions[0].id);
  }

  async function open(id: string) {
    try {
      const view = await api.loadSession(id);
      record = view.record;
      checks = view.checks;
      selected = record.analysis.spikes.length ? 0 : -1;
    } catch (e) {
      status = message(e);
    }
  }

  async function startRecording(elevated: boolean) {
    busy = true;
    status = "";
    needsPermission = false;
    try {
      await api.startRecording(elevated);
      status = "Recording. It stops and saves when the game closes.";
      await refreshLive();
    } catch (e) {
      const m = message(e);
      if (m === "access_denied") needsPermission = true;
      else if (m === "declined") status = "The administrator prompt was declined, so nothing is being recorded.";
      else if (m === "no game running") status = "Start a game first. FrameDoctor records the game that last had focus.";
      else status = `Couldn't start recording: ${m}`;
    } finally {
      busy = false;
    }
  }

  async function stopRecording() {
    busy = true;
    try {
      const s = await api.stopRecording();
      status = `Saved: ${s.game}, ${formatDuration(s.duration_s)}, ${s.spikes} spikes.`;
      await refreshLive();
      await loadList(true);
    } catch (e) {
      const m = message(e);
      status = m === "no_frames" ? "No frames were recorded. The game may have closed at once, or it doesn't draw with DirectX, Vulkan or OpenGL." : `Couldn't save the recording: ${m}`;
    } finally {
      busy = false;
    }
  }

  async function allow() {
    busy = true;
    try {
      await api.allowRecording(true);
      needsPermission = false;
      status = "Recording is allowed for your account. Sign out of Windows and back in once; after that recordings won't ask for administrator approval.";
      permission = await api.recordingPermission();
    } catch (e) {
      status = `Not changed: ${message(e)}`;
    } finally {
      busy = false;
    }
  }

  const spike = $derived(record && selected >= 0 ? record.analysis.spikes[selected] : null);

  $effect(() => {
    if (live.recordedTick) loadList(true);
  });

  onMount(async () => {
    try {
      permission = await api.recordingPermission();
      await loadList();
    } catch (e) {
      status = message(e);
    }
  });
</script>

<section>
  <div class="page-head">
    <div>
      <h1>Stutter Detective</h1>
      <p>Records every frame of a game session, marks the stutters, and names what else was busy at that moment.</p>
    </div>
    {#if live.recording}
      <button class="primary" onclick={stopRecording} disabled={busy}>{busy ? "Saving…" : `Stop and save ${live.recording.game}`}</button>
    {:else}
      <button class="primary" onclick={() => startRecording(false)} disabled={busy}>{busy ? "Starting…" : "Record the running game"}</button>
    {/if}
  </div>

  {#if permission && permission.member && !permission.active}
    <p class="hint">Recording permission is set for your account. Sign out of Windows and back in to use it.</p>
  {/if}

  {#if needsPermission}
    <div class="permission">
      <p><strong>Recording needs permission.</strong> Frame times come from Windows event tracing, which only administrators and members of the "Performance Log Users" group can start.</p>
      <div class="buttons">
        <button class="primary" onclick={allow} disabled={busy}>Allow recording without prompts</button>
        <button class="secondary" onclick={() => startRecording(true)} disabled={busy}>Record as administrator this time</button>
      </div>
      <p class="muted small">Allowing adds your account to Performance Log Users (one administrator prompt, then sign out and in). You can undo it on the Changes page.</p>
    </div>
  {/if}

  {#if status}<p class="status" aria-live="polite">{status}</p>{/if}

  {#if !sessions.length}
    <p class="muted">No recordings yet. Start a game, then press "Record the running game", or turn on recording in Session Mode.</p>
  {:else}
    <div class="layout">
      <ul class="sessions" aria-label="Recordings">
        {#each sessions as s (s.id)}
          <li>
            <button class:current={record?.meta.id === s.id} onclick={() => open(s.id)}>
              <strong>{s.game}</strong>
              <span class="muted small">{formatWhen(s.started_unix)}</span>
              <span class="small">{s.avg_fps.toFixed(0)} fps average, {s.spikes} spikes</span>
            </button>
          </li>
        {/each}
      </ul>

      {#if record}
        {@const sum = record.analysis.summary}
        <div class="detail">
          <h2>{record.meta.game}</h2>
          <p class="muted">{formatWhen(record.meta.started_unix)}, {formatDuration(sum.duration_s)}, {sum.frames.toLocaleString()} frames</p>
          <dl class="figures">
            <div><dt>{sum.frame_generation ? "Average, real frames" : "Average"}</dt><dd class="figure">{sum.avg_fps.toFixed(1)}<small> fps</small></dd></div>
            {#if sum.frame_generation && sum.presented_fps}
              <div><dt>Shown with frame generation</dt><dd class="figure">{sum.presented_fps.toFixed(1)}<small> fps</small></dd></div>
            {/if}
            <div><dt>1% low</dt><dd class="figure">{sum.low1_fps.toFixed(1)}<small> fps</small></dd></div>
            <div><dt>0.1% low</dt><dd class="figure">{sum.low01_fps.toFixed(1)}<small> fps</small></dd></div>
            <div><dt>Slowest 1% of frames</dt><dd class="figure">{sum.p99_ms.toFixed(1)}<small> ms or more</small></dd></div>
            <div><dt>Spikes</dt><dd class="figure spikes">{record.analysis.spikes.length}</dd></div>
          </dl>

          {#if sum.frame_generation}
            <p class="muted small">Frame generation is on: a generated frame is shown between real ones. Stutter is judged on the frames the game actually rendered, which is what you feel.</p>
          {/if}
          <StutterChart {record} bind:selected />

          {#if spike}
            <div class="spike">
              <h3>Spike at {(spike.t_ms / 1000).toFixed(1)} s: {spike.frame_ms.toFixed(1)} ms, against {spike.baseline_ms.toFixed(1)} ms usually</h3>
              <ul>
                {#each spike.causes as c, i (i)}
                  <li><strong>{causeName[c.kind]}</strong> <span class="muted">{c.evidence}</span></li>
                {/each}
              </ul>
            </div>
          {:else if !record.analysis.spikes.length}
            <p class="clean">No spikes: frame times stayed steady through the whole session.</p>
          {/if}

          {#if record.analysis.offenders.length}
            <h3 class="sub">Behind repeated spikes</h3>
            <ul class="plain">
              {#each record.analysis.offenders as o (o.name)}<li>{o.name}, in {o.spikes} spikes</li>{/each}
            </ul>
          {/if}

          {#each checks as c (c.id)}
            <div class="hint">
              <p>{c.summary}</p>
              {#each c.actions as a, i (i)}{#if a.kind === "Steps"}<p class="muted small">{a.text}</p>{/if}{/each}
            </div>
          {/each}

          {#if record.analysis.spikes.length}
            <h3 class="sub">All spikes</h3>
            <table>
              <thead><tr><th>Time</th><th>Frame</th><th>Usually</th><th>Likely cause</th></tr></thead>
              <tbody>
                {#each record.analysis.spikes as s, i (i)}
                  <tr class:current={i === selected}>
                    <td class="figure"><button class="cell" onclick={() => (selected = i)} aria-pressed={i === selected}>{(s.t_ms / 1000).toFixed(1)} s</button></td>
                    <td class="figure">{s.frame_ms.toFixed(1)} ms</td>
                    <td class="figure">{s.baseline_ms.toFixed(1)} ms</td>
                    <td>{causeName[s.causes[0]?.kind ?? "NoneFound"]}{s.causes[0]?.process ? `: ${s.causes[0].process}` : ""}</td>
                  </tr>
                {/each}
              </tbody>
            </table>
          {/if}
        </div>
      {/if}
    </div>
  {/if}
</section>

<style>
  .layout {
    display: grid;
    grid-template-columns: 220px minmax(0, 1fr);
    gap: 20px;
    align-items: start;
  }
  .sessions {
    list-style: none;
    margin: 0;
    padding: 0;
    border: 1px solid var(--rule);
    border-radius: 6px;
    background: var(--surface);
  }
  .sessions li + li {
    border-top: 1px solid var(--rule);
  }
  .sessions button {
    display: grid;
    width: 100%;
    text-align: left;
    padding: 9px 12px;
    border: 0;
    border-left: 3px solid transparent;
    background: none;
  }
  .sessions button.current {
    border-left-color: #b8322f;
    background: #fdf1f0;
  }
  .detail {
    display: grid;
    gap: 12px;
    min-width: 0;
  }
  .figures {
    display: flex;
    flex-wrap: wrap;
    gap: 8px 28px;
    margin: 4px 0;
  }
  .figures dt {
    font-size: 12.5px;
    color: var(--ink-soft);
  }
  .figures dd {
    margin: 0;
    font-size: 26px;
    font-weight: 600;
    line-height: 1.1;
  }
  .figures small {
    font-size: 13px;
    font-weight: 400;
    color: var(--ink-soft);
  }
  .figures .spikes {
    color: #b8322f;
  }
  .spike {
    padding: 10px 14px;
    background: var(--surface);
    border: 1px solid var(--rule);
    border-left: 4px solid #b8322f;
    border-radius: 4px;
  }
  .spike ul,
  .plain {
    margin: 6px 0 0;
    padding-left: 18px;
  }
  .spike li {
    margin: 2px 0;
  }
  .sub {
    margin-top: 6px;
  }
  table {
    border-collapse: collapse;
    width: 100%;
    background: var(--surface);
    border: 1px solid var(--rule);
  }
  th,
  td {
    text-align: left;
    padding: 6px 10px;
    border-bottom: 1px solid var(--rule);
    font-size: 13px;
  }
  th {
    font-weight: 600;
    color: var(--ink-soft);
  }
  .cell {
    border: 0;
    background: none;
    padding: 0;
    font: inherit;
    color: var(--info);
    text-decoration: underline;
  }
  tr.current {
    background: #fdf1f0;
  }
  .permission {
    display: grid;
    gap: 10px;
    padding: 14px;
    margin-bottom: 14px;
    background: var(--surface);
    border: 1px solid var(--rule);
    border-left: 4px solid var(--info);
    border-radius: 6px;
  }
  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
  }
  .hint {
    color: var(--info);
  }
  .status {
    margin-bottom: 12px;
  }
  .clean {
    color: var(--ok);
  }
  .small {
    font-size: 12.5px;
  }
  @media (max-width: 900px) {
    .layout {
      grid-template-columns: 1fr;
    }
  }
</style>
