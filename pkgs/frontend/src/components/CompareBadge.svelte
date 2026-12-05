<script lang="ts">
  import { compareStore } from '../stores/compareStore';

  let count = 0;
  const unsub = compareStore.subscribe((ids) => {
    count = ids.length;
  });
</script>

{#if count > 0}
  <button class="lc-compare-badge" aria-label="Sản phẩm đang so sánh">
    {count}
  </button>
{/if}

<style>
  .lc-compare-badge {
    @apply ml-2 px-2 py-1 text-xs font-medium bg-primary text-white rounded-full min-h-[28px] inline-flex items-center;
  }
</style>
