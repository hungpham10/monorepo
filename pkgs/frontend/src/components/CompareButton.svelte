<script lang="ts">
  import { compareStore } from '../stores/compareStore';

  export let productId: string;

  let added = false;

  function handleClick() {
    compareStore.add(productId);
    added = true;
    setTimeout(() => (added = false), 2000);
  }
</script>

<button
  class:lc-compare-btn={true}
  class:lc-compare-btn-added={added}
  on:click={handleClick}
>
  {#if added}
    ✓ Đã thêm
  {:else}
    So sánh
  {/if}
</button>

<style>
  .lc-compare-btn {
    @apply w-full py-2 text-sm border border-gray-200 rounded-md min-h-[44px] text-text transition-colors;
  }
  .lc-compare-btn-added {
    @apply border-primary bg-primary text-white;
  }
</style>
