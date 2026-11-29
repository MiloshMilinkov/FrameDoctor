<script lang="ts">
  import { api, message } from "../lib/api";
  import { formatWhen, live, refreshLive } from "../lib/live.svelte";
  import type { AppChoice, AutostartStatus, Game, Settings } from "../lib/types";

  let settings = $state<Settings | null>(null);
  let autostart = $state<AutostartStatus | null>(null);
  let games = $state<Game[]>([]);
  let apps = $state<AppChoice[]>([]);
  let pick = $state("");
  let newPath = $state("");
  let error = $state("");
  let saved = $state("");

  const normKey = (p: string) => p.replace(/\//g, "\\").replace(/\\+$/, "").toLowerCase();

  async function load() {
    try {
      [settings, games, apps, autostart] = await Promise.all([api.getSettings(), api.listGames(), api.runningApps(), api.autostartStatus()]);
    } catch (e) {
      error = message(e);
    }
  }

  async function save() {
    if (!settings) return;
    error = "";
    try {
      await api.saveSettings($state.snapshot(settings));
      autostart = await api.autostartStatus();
      saved = "Saved.";
      setTimeout(() => (saved = ""), 1500);
    } catch (e) {
      error = message(e);
    }
  }

  function addApp() {
    const a = apps.find((x) => x.exe_name === pick);
    if (!settings || !a) return;
    if (!settings.default_profile.close_apps.some((x) => x.exe_name.toLowerCase() === a.exe_name.toLowerCase())) {
      settings.default_profile.close_apps.push({ exe_name: a.exe_name, exe: a.exe });
      save();
    }
    pick = "";
  }

  function removeApp(name: string) {
    if (!settings) return;
    settings.default_profile.close_apps = settings.default_profile.close_apps.filter((x) => x.exe_name !== name);
    save();
  }

  function gameEnabled(g: Game) {
    return settings?.overrides[normKey(g.install_dir)]?.enabled ?? true;
  }

  function setGame(g: Game, enabled: boolean) {
    if (!settings) return;
    const key = normKey(g.install_dir);
    if (enabled) delete settings.overrides[key];
    else settings.overrides[key] = { enabled: false, profile: null };
    save();
  }

  async function addPath() {
    const p = newPath.trim();
    if (!settings || !p) return;
    if (!settings.user_paths.includes(p)) settings.user_paths.push(p);
    newPath = "";
    await save();
    games = await api.listGames();
  }

  async function removePath(p: string) {
    if (!settings) return;
    settings.user_paths = settings.user_paths.filter((x) => x !== p);
    await save();
    games = await api.listGames();
  }

  async function endNow() {
    await api.endSession();
    await refreshLive();
  }

  const boardState = $derived(live.session ? (live.session.in_focus ? "focus" : "background") : settings?.session_mode ? "waiting" : "off");
  const selectable = $derived(apps.filter((a) => a.closeable && !settings?.default_profile.close_apps.some((x) => x.exe_name.toLowerCase() === a.exe_name.toLowerCase())));
  const unsafeApps = $derived(apps.filter((a) => !a.closeable));
  const pickedLauncher = $derived(apps.find((a) => a.exe_name === pick)?.launcher ?? false);

  $effect(() => {
    void live.settingsTick;
    load();
  });
</script>

<section>
  <div class="page-head">
    <div>
      <h1>Session Mode</h1>
      <p>When a game takes focus, FrameDoctor prepares the PC. When it closes, everything goes back, even after a crash or restart.</p>
    </div>
  </div>

  {#if error}<p class="error">{error}</p>{/if}

  <div class="board {boardState}" role="status" aria-live="polite">
    <span class="lamp" aria-hidden="true"></span>
    <div class="board-text">
      {#if live.session}
        <h2>{live.session.in_focus ? `${live.session.game} is in focus` : `${live.session.game} is in the background`}</h2>
        <p>
          {live.session.in_focus ? "Your PC is prepared for it." : "Your PC stays prepared until the game closes."}
          Everything goes back when the game closes. Started {formatWhen(live.session.started_unix)}.
        </p>
        <ul class="prepared">
          {#each live.session.changes as c, i (i)}<li><span class="tick" aria-hidden="true">✓</span>{c}</li>{/each}
          {#if !live.session.changes.length}<li><span class="tick" aria-hidden="true">✓</span>Already prepared: nothing needed changing</li>{/if}
          {#if live.session.recording}<li><span class="rec" aria-hidden="true"></span>Recording frame times</li>{/if}
        </ul>
        {#each live.session.notes as n, i (i)}<p class="muted small">{n}</p>{/each}
      {:else if settings?.session_mode}
        <h2>Waiting for a game</h2>
        <p>When a game takes focus, FrameDoctor prepares the PC and shows it here.</p>
      {:else}
        <h2>Session Mode is off</h2>
        <p>Turn it on below to prepare the PC automatically whenever you play.</p>
      {/if}
    </div>
    {#if live.session}
      <button class="secondary" onclick={endNow}>End session now</button>
    {/if}
  </div>

  {#if settings}
    <label class="switch-row">
      <input type="checkbox" bind:checked={settings.session_mode} onchange={save} />
      <span>
        <strong>Use Session Mode</strong>
        <span class="muted">Applies to every game below that's switched on. Off by default; nothing changes until you turn it on.</span>
      </span>
    </label>

    <h2 class="sub">While a game runs</h2>
    <div class="block">
      <label class="check">
        <input type="checkbox" bind:checked={settings.default_profile.raise_power_plan} onchange={save} />
        <span>Switch to the High performance (or Ultimate) power plan</span>
      </label>
      <label class="check">
        <input type="checkbox" bind:checked={settings.default_profile.record} onchange={save} />
        <span>Record frame times with Stutter Detective <span class="muted">(needs recording allowed on the Stutter Detective page)</span></span>
      </label>

      <h3>Close these apps, and reopen them afterwards</h3>
      {#if settings.default_profile.close_apps.length}
        <ul class="chips">
          {#each settings.default_profile.close_apps as a (a.exe_name)}
            <li>{a.exe_name} <button class="link" onclick={() => removeApp(a.exe_name)} aria-label="Stop closing {a.exe_name}">Remove</button></li>
          {/each}
        </ul>
      {:else}
        <p class="muted">None yet. Sync apps (OneDrive, Dropbox) and browsers are common picks.</p>
      {/if}
      <div class="add">
        <select bind:value={pick} aria-label="Running app to close during games">
          <option value="">Pick a running app…</option>
          {#each selectable as a (a.exe_name)}
            <option value={a.exe_name}>{a.exe_name}{a.launcher ? " (game launcher)" : ""}</option>
          {/each}
        </select>
        <button class="secondary" onclick={addApp} disabled={!pick}>Add</button>
      </div>
      {#if pickedLauncher}
        <p class="warn">Game launchers are never closed while one of their own games runs; many games need them.</p>
      {/if}
      {#if unsafeApps.length}
        <p class="muted small">Can't be closed safely (no window and no documented way to quit): {unsafeApps.map((a) => a.exe_name).join(", ")}.</p>
      {/if}
      <p class="muted small">Apps are asked to close and given 10 seconds. FrameDoctor never force-quits them. Windows has no supported way to turn on Do Not Disturb, so use its own setting: Settings, System, Notifications, "When playing a game".</p>
    </div>

    <h2 class="sub">Games</h2>
    <div class="block">
      {#if games.length}
        <ul class="games">
          {#each games as g (g.install_dir)}
            <li>
              <label class="check">
                <input type="checkbox" checked={gameEnabled(g)} onchange={(e) => setGame(g, e.currentTarget.checked)} />
                <span>{g.name} <span class="muted small">{g.launcher === "User" ? "your folder" : g.launcher}</span></span>
              </label>
            </li>
          {/each}
        </ul>
      {:else}
        <p class="muted">No games found yet. Steam, Epic, GOG and Xbox app libraries are found automatically; add other folders below.</p>
      {/if}

      <h3>Your game folders</h3>
      <p class="muted small">For launchers FrameDoctor doesn't read (Ubisoft Connect, EA app, Battle.net). Each subfolder counts as one game; you can also add a single game's .exe.</p>
      {#each settings.user_paths as p (p)}
        <div class="path"><span>{p}</span> <button class="link" onclick={() => removePath(p)}>Remove</button></div>
      {/each}
      <div class="add">
        <input type="text" bind:value={newPath} placeholder="E:\Games" aria-label="Game folder or exe path" />
        <button class="secondary" onclick={addPath} disabled={!newPath.trim()}>Add folder</button>
      </div>
    </div>

    <label class="switch-row">
      <input type="checkbox" bind:checked={settings.autostart} onchange={save} />
      <span>
        <strong>Start FrameDoctor with Windows</strong>
        <span class="muted">Starts in the tray, so Session Mode is ready when you play.</span>
        {#if autostart?.enabled && autostart.blocked_by_windows}
          <span class="warn">Windows has FrameDoctor turned off in Startup apps, so it won't start. Turn it on in Settings, Apps, Startup.</span>
        {:else if autostart?.enabled && autostart.registered}
          <span class="ok-note">Set: FrameDoctor starts in the tray when you sign in.</span>
        {/if}
      </span>
    </label>
    {#if saved}<p class="saved" aria-live="polite">{saved}</p>{/if}
  {/if}
</section>

<style>
  .board {
    display: grid;
    grid-template-columns: 30px 1fr auto;
    gap: 14px;
    align-items: start;
    padding: 16px 18px;
    margin-bottom: 18px;
    background: var(--surface);
    border: 1px solid var(--rule);
    border-left: 5px solid var(--rule-strong);
    border-radius: 6px;
  }
  .board-text {
    display: grid;
    gap: 6px;
  }
  .board.focus {
    background: #ecf7f3;
    border-color: #bfe3d7;
    border-left-color: var(--ok);
  }
  .board.background {
    background: #fff8ec;
    border-color: #ecd2a6;
    border-left-color: var(--warn);
  }
  .lamp {
    position: relative;
    width: 18px;
    height: 18px;
    margin: 4px 0 0 4px;
    border-radius: 50%;
    background: #b9c3ce;
  }
  .waiting .lamp {
    background: transparent;
    border: 3px solid #9aa8b6;
  }
  .background .lamp {
    background: var(--warn);
  }
  .focus .lamp {
    background: var(--ok);
  }
  /* One live signal: the lamp breathes while the game has focus. */
  .focus .lamp::after {
    content: "";
    position: absolute;
    inset: -6px;
    border-radius: 50%;
    border: 2px solid var(--ok);
    animation: breathe 2.4s ease-out infinite;
  }
  @keyframes breathe {
    from {
      transform: scale(0.6);
      opacity: 0.9;
    }
    to {
      transform: scale(1.5);
      opacity: 0;
    }
  }
  .prepared {
    list-style: none;
    margin: 2px 0 0;
    padding: 0;
    display: grid;
    gap: 3px;
  }
  .tick {
    display: inline-block;
    width: 20px;
    color: var(--ok);
    font-weight: 700;
  }
  .background .tick {
    color: var(--warn);
  }
  .rec {
    display: inline-block;
    width: 9px;
    height: 9px;
    margin: 0 11px 1px 2px;
    border-radius: 50%;
    background: #b8322f;
  }
  .switch-row {
    display: flex;
    gap: 12px;
    align-items: flex-start;
    padding: 12px 14px;
    background: var(--surface);
    border: 1px solid var(--rule);
    border-radius: 6px;
    margin-bottom: 8px;
  }
  .switch-row > span {
    display: grid;
  }
  .switch-row input,
  .check input {
    margin-top: 4px;
    width: 16px;
    height: 16px;
    accent-color: var(--ink);
  }
  .sub {
    margin: 22px 0 8px;
  }
  .block {
    display: grid;
    gap: 8px;
    padding: 14px;
    background: var(--surface);
    border: 1px solid var(--rule);
    border-radius: 6px;
  }
  .block h3 {
    margin-top: 10px;
  }
  .check {
    display: flex;
    gap: 10px;
    align-items: flex-start;
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .chips li {
    padding: 3px 4px 3px 10px;
    border: 1px solid var(--rule-strong);
    border-radius: 4px;
  }
  .link {
    border: 0;
    background: none;
    padding: 0 6px;
    color: var(--info);
    text-decoration: underline;
  }
  .add {
    display: flex;
    gap: 8px;
  }
  select {
    font: inherit;
    padding: 5px 8px;
    border: 1px solid var(--rule-strong);
    border-radius: 4px;
    min-width: 260px;
  }
  .games {
    list-style: none;
    margin: 0;
    padding: 0;
    columns: 2 260px;
  }
  .games li {
    break-inside: avoid;
    padding: 3px 0;
  }
  .path {
    font-family: var(--display);
  }
  .small {
    font-size: 12.5px;
  }
  .warn {
    color: var(--warn);
  }
  .ok-note {
    color: var(--ok);
  }
  .error {
    color: var(--error);
  }
  .saved {
    color: var(--ok);
  }
</style>
