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

  /** Đủ 2 sản phẩm thì đi so sánh; chưa đủ thì mở popup chọn thêm. */
  function startCompare() {
    if ($compareStore.length >= 2) {
      window.location.assign('/compare');
      return;
    }
    openComparePicker();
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
    <button class="lc-compare-now" on:click={startCompare}>So Sánh Ngay</button>
  </div>
{/if}

<CompareConflict />
<ComparePicker {apiBase} />

<style>
  /* Figma 3847:4655: thanh cố định đáy 393×97, padding 16/24, cách nhau 16px,
     viền trên #F0F0F0 (không đổ bóng). Thêm safe-area để không chạm home
     indicator khi mở trong Zalo/webview. */
  .lc-compare-bar {
    @apply fixed bottom-0 left-1/2 -translate-x-1/2 z-50 w-full max-w-[393px] bg-white flex items-center gap-4;
    height: calc(97px + env(safe-area-inset-bottom, 0px));
    padding: 16px 24px calc(16px + env(safe-area-inset-bottom, 0px));
    border-top: 1px solid #f0f0f0;
  }
  .lc-compare-thumbs {
    @apply flex items-center gap-2 flex-1 min-w-0 overflow-hidden;
  }
  .lc-compare-thumb-wrap {
    @apply relative flex-shrink-0;
  }
  .lc-compare-remove {
    @apply absolute flex items-center justify-center;
    top: 0;
    right: 0;
    width: 16px;
    height: 16px;
    padding: 2px;
    border: 0;
    background: transparent;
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
