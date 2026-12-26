<script lang="ts">
  import { compareStore } from '../../stores/compareStore';
  import { openComparePicker } from '../../stores/compareUiStore';
  import { createApiClient, fetchCompare, type ApiClient, type CompareItem } from '../../lib/api';
  import { imageUrl } from '../../lib/images';
  import CdnImage from '../shared/CdnImage.svelte';
  import CompareConflict from './CompareConflict.svelte';
  import ComparePicker from './ComparePicker.svelte';

  /** Base API theo tenant; rỗng → đọc meta lc-api-base của trang */
  export let apiBase = '';
  const client: ApiClient | undefined = apiBase ? createApiClient(apiBase) : undefined;

  let items: CompareItem[] = [];
  const browser = typeof window !== 'undefined';

  async function loadThumbs() {
    if (!browser) return;
    const ids = compareStore.ids();
    if (!ids.length) {
      items = [];
      return;
    }
    try {
      items = await fetchCompare(ids, client);
    } catch {
      items = [];
    }
  }

  // Nạp thumbnail mỗi lần danh sách chọn đổi (store là source of truth).
  $: {
    const ids = $compareStore.map((e) => e.id).join(',');
    if (browser) loadThumbs();
  }
</script>

{#if $compareStore.length > 0}
  <div class="lc-compare-bar" role="region" aria-label="Sản phẩm đang chọn để so sánh">
    <div class="lc-compare-thumbs">
      {#each items as item}
        <CdnImage src={imageUrl(item.image_url)} alt={item.name} class="lc-compare-thumb" />
      {/each}
      {#if items.length === 0}
        <span class="lc-compare-count">{$compareStore.length} sản phẩm</span>
      {/if}
    </div>
    <span class="lc-compare-amp">&amp;</span>
    <button class="lc-compare-now" on:click={openComparePicker}>So Sánh Ngay</button>
  </div>
{/if}

<CompareConflict />
<ComparePicker {apiBase} />

<style>
  /* Figma: thanh cố định đáy 393×97 */
  .lc-compare-bar {
    @apply fixed bottom-0 left-1/2 -translate-x-1/2 z-50 w-full max-w-[393px] h-[97px] bg-white border-t border-gray-200 flex items-center gap-3 px-4;
    box-shadow: 0 -6px 20px rgb(0 0 0 / 10%);
  }
  .lc-compare-thumbs {
    @apply flex items-center gap-2 flex-1 min-w-0 overflow-hidden;
  }
  .lc-compare-thumb {
    @apply w-[64px] h-[64px] rounded-md object-cover flex-shrink-0 border border-gray-100;
  }
  .lc-compare-count {
    @apply text-sm text-gray-500;
    font-family: var(--font-lato);
  }
  .lc-compare-amp {
    @apply text-lg;
    color: var(--lc-ink, #2a4659);
    font-family: var(--font-lato);
  }
  .lc-compare-now {
    @apply w-[148px] h-[40px] rounded-md flex-shrink-0;
    border: 0;
    background: var(--lc-cta, #fbab45);
    color: var(--lc-ink, #2a4659);
    font-family: var(--font-lato);
    font-weight: 500;
    font-size: 14px;
    line-height: 21px;
  }
</style>
