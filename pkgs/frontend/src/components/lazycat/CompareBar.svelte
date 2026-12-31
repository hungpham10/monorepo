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
    if ($compareStore.length >= 2) window.location.assign('/compare');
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
              <path d="M2.5 2.5l7 7M9.5 2.5l-7 7" stroke="#2A4659" stroke-width="2" stroke-linecap="round" />
            </svg>
          </button>
        </span>
      {/each}
      {#if items.length === 0}
        <span class="lc-compare-count">{$compareStore.length} sản phẩm</span>
      {/if}
      <!-- Figma 3847:4721: còn thiếu 1 sản phẩm → "&" + ô trống "+ Thêm" mở popup chọn -->
      {#if $compareStore.length < 2}
        {#if items.length > 0}
          <span class="lc-compare-amp">&amp;</span>
        {/if}
        <button
          class="lc-compare-add"
          aria-label="Thêm sản phẩm để so sánh"
          on:click={openComparePicker}
        >
          <svg width="20" height="20" viewBox="0 0 20 20" fill="none" aria-hidden="true">
            <rect x="9" y="4" width="2" height="13" rx="1" fill="#E0830D" />
            <rect x="3" y="10" width="13" height="2" rx="1" fill="#E0830D" />
          </svg>
          <span>Thêm</span>
        </button>
      {/if}
    </div>
    <button class="lc-compare-now" disabled={$compareStore.length < 2} on:click={startCompare}>So Sánh Ngay</button>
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
  /* Figma 3847:4850: ô trống 64×64 viền #D6D8D9, icon plus 20 + "Thêm" 14/500
     xếp dọc (gap 0), căn giữa, chữ cam #E0830D. */
  .lc-compare-add {
    @apply flex flex-col items-center justify-center flex-shrink-0;
    width: 64px;
    height: 64px;
    border: 1px solid #d6d8d9;
    border-radius: 6px;
    background: #ffffff;
    color: #e0830d;
    font-family: var(--font-lato);
    font-weight: 500;
    font-size: 14px;
    line-height: 21px;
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
  .lc-compare-now:disabled {
    background: #e4e4e4;
    color: #828282;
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
