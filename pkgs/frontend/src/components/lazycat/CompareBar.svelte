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

  /** Bỏ một thumbnail khỏi thanh so sánh (icon × trên Figma 3847:4497). */
  function remove(id: string, productType: CompareItem['product_type']) {
    compareStore.toggle({ id, product_type: productType });
  }
</script>

{#if $compareStore.length > 0}
  <div class="lc-compare-bar" role="region" aria-label="Sản phẩm đang chọn để so sánh">
    <div class="lc-compare-thumbs">
      {#each items as item, i (item.id)}
        {#if i > 0}
          <span class="lc-compare-amp">&amp;</span>
        {/if}
        <span class="lc-compare-thumb-wrap">
          <CdnImage src={imageUrl(item.image_url)} alt={item.name} class="lc-compare-thumb" />
          <!-- Figma: icon x 12×12 ở góc trên-phải thumbnail -->
          <button
            class="lc-compare-remove"
            aria-label={`Bỏ ${item.name} khỏi so sánh`}
            on:click={() => remove(item.id, item.product_type)}
          >
            <svg width="12" height="12" viewBox="0 0 12 12" fill="none" aria-hidden="true">
              <path d="M1 1l10 10M11 1L1 11" stroke="#2A4659" stroke-width="1.5" stroke-linecap="round" />
            </svg>
          </button>
        </span>
      {/each}
      {#if items.length === 0}
        <span class="lc-compare-count">{$compareStore.length} sản phẩm</span>
      {/if}
    </div>
    <button class="lc-compare-now" on:click={openComparePicker}>So Sánh Ngay</button>
  </div>
{/if}

<CompareConflict />
<ComparePicker {apiBase} />

<style>
  /* Figma: thanh cố định đáy 393×97, padding 16/24, cách nhau 16px.
     Thêm safe-area để không chạm home indicator khi mở trong Zalo/webview. */
  .lc-compare-bar {
    @apply fixed bottom-0 left-1/2 -translate-x-1/2 z-50 w-full max-w-[393px] bg-white border-t border-gray-200 flex items-center gap-4;
    height: calc(97px + env(safe-area-inset-bottom, 0px));
    padding: 16px 24px calc(16px + env(safe-area-inset-bottom, 0px));
    box-shadow: 0 -6px 20px rgb(0 0 0 / 10%);
  }
  .lc-compare-thumbs {
    @apply flex items-center gap-2 flex-1 min-w-0 overflow-hidden;
  }
  .lc-compare-thumb-wrap {
    @apply relative flex-shrink-0;
  }
  .lc-compare-remove {
    @apply absolute rounded-full bg-white flex items-center justify-center;
    top: 2px;
    right: 2px;
    width: 16px;
    height: 16px;
    padding: 2px;
    border: 0;
  }
  .lc-compare-count {
    @apply text-sm text-gray-500;
    font-family: var(--font-lato);
  }
  /* Figma: dấu "&" 10×21 nằm giữa hai thumbnail */
  .lc-compare-amp {
    color: var(--lc-ink, #2a4659);
    font-family: var(--font-lato);
    font-weight: 400;
    font-size: 14px;
    line-height: 21px;
  }
  .lc-compare-now {
    @apply w-[148px] h-[40px] rounded-md flex-shrink-0 ml-auto;
    border: 0;
    background: var(--lc-cta, #fbab45);
    color: var(--lc-ink, #2a4659);
    font-family: var(--font-lato);
    font-weight: 500;
    font-size: 14px;
    line-height: 21px;
  }
</style>
