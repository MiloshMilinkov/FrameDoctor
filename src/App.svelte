<script lang="ts">
  const pages = ["Health Check", "Session Mode", "Stutter Detective", "Changes"] as const;
  let current = $state<(typeof pages)[number]>("Health Check");
</script>

<div class="shell">
  <nav>
    <h1>FrameDoctor</h1>
    {#each pages as page (page)}
      <button class:active={current === page} onclick={() => (current = page)}>{page}</button>
    {/each}
  </nav>
  <main>
    <h2>{current}</h2>
  </main>
</div>

<style>
  :global(body) {
    margin: 0;
    font-family: "Segoe UI", system-ui, sans-serif;
    background: #111418;
    color: #e6e8eb;
  }
  .shell {
    display: grid;
    grid-template-columns: 200px 1fr;
    height: 100vh;
  }
  nav {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 16px 12px;
    background: #171b21;
  }
  h1 {
    font-size: 18px;
    margin: 0 0 16px 8px;
  }
  nav button {
    text-align: left;
    padding: 8px 10px;
    border: 0;
    border-radius: 6px;
    background: transparent;
    color: inherit;
    font: inherit;
    cursor: pointer;
  }
  nav button.active {
    background: #26303b;
  }
  main {
    padding: 20px 28px;
    overflow: auto;
  }
</style>
