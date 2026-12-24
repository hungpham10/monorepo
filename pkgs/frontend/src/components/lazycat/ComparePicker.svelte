<script lang="ts">
  import { compareStore } from '../../stores/compareStore';
  import { compareUiStore, closeCompareUi } from '../../stores/compareUiStore';
  import { createApiClient, fetchProducts, type ApiClient } from '../../lib/api';
  import { imageUrl } from '../../lib/images';
  import CdnImage from '../shared/CdnImage.svelte';
  import type { Product } from '../../lib/mocks/products';

  /** Base API theo tenant; rỗng → đọc meta lc-api-base của trang */
  export let apiBase = '';
  const client: ApiClient | undefined = apiBase ? createApiClient(apiBase) : undefined;

  let products: Product[] = [];
  let loading = false;
  let search = '';
  let loadedFor: string | null = null;

  const browser = typeof window !== 'undefined';

  async function load() {
    if (!browser) return;
    const type = compareStore.knownType() || 'dry';
    if (loadedFor === type) return;
    loadedFor = type;
    loading = true;
    try {
      const res = await fetchProducts({ type, limit: 50 }, client);
      products = res.items || [];
    } catch {
      products = [];
    } finally {
      loading = false;
    }
  }

  $: {
    if ($compareUiStore.pickerOpen) load();
    else loadedFor = null;
  }

  $: filtered = search.trim()
    ? products.filter((p) => p.name.toLowerCase().includes(search.trim().toLowerCase()))
    : products;

  $: canConfirm = $compareStore.length >= 2;

  function toggle(p: Product) {
    compareStore.toggle({ id: p.id, product_type: p.product_type });
  }

  function confirm() {
    closeCompareUi();
    if (typeof window !== 'undefined') window.location.assign('/compare');
  }
</script>

{#if $compareUiStore.pickerOpen}
  <div class="lc-picker-overlay" on:click={closeCompareUi}></div>
  <div class="lc-picker" role="dialog" aria-modal="true" aria-labelledby="lc-picker-title">
    <button class="lc-picker-close" on:click={closeCompareUi} aria-label="Đóng">×</button>
    <h2 id="lc-picker-title" class="lc-picker-title">Chọn sản phẩm</h2>
    <input
      class="lc-picker-search"
      type="search"
      placeholder="Nhập tên hạt, pate..."
      aria-label="Tìm sản phẩm để so sánh"
      bind:value={search}
    />
    <div class="lc-picker-list">
      {#if loading}
        <p class="lc-picker-note">Đang tải...</p>
      {:else if filtered.length === 0}
        <p class="lc-picker-note">Chưa có sản phẩm nào.</p>
      {:else}
        {#each filtered as p}
          {@const sel = $compareStore.some((e) => e.id === p.id)}
          <div class="lc-picker-row">
            <CdnImage src={imageUrl(p.image_url)} alt={p.name} class="lc-picker-img" />
            <div class="lc-picker-info">
              {#if p.brand}<p class="lc-picker-brand">{p.brand}</p>{/if}
              <p class="lc-picker-name">{p.name}</p>
            </div>
            <button
              class="lc-picker-toggle"
              class:lc-picker-toggle-selected={sel}
              on:click={() => toggle(p)}
              aria-pressed={sel}
            >
              {sel ? 'Đã chọn' : 'So sánh'}
            </button>
          </div>
        {/each}
      {/if}
    </div>
    <button class="lc-picker-ok" disabled={!canConfirm} on:click={confirm}>OK</button>
  </div>
{/if}

<style>
  .lc-picker-overlay {
    @apply fixed inset-0 bg-black/50 z-[60];
  }
  .lc-picker {
    @apply fixed left-1/2 top-1/2 -translate-x-1/2 -translate-y-1/2 z-[61] bg-white rounded-lg p-6 w-[345px] max-w-[calc(100vw-32px)] max-h-[85vh] flex flex-col;
    box-shadow: 0 12px 32px rgb(0 0 0 / 18%);
  }
  .lc-picker-close {
    @apply absolute top-2 right-3 text-2xl leading-none;
    color: var(--lc-ink, #2a4659);
  }
  .lc-picker-title {
    font-family: var(--font-lato);
    font-weight: 600;
    font-size: 16px;
    line-height: 24px;
    color: var(--lc-ink, #2a4659);
    margin-bottom: 12px;
  }
  .lc-picker-search {
    @apply w-full h-[40px] border border-gray-300 rounded-md px-3 outline-none mb-3;
    font-family: var(--font-lato);
    font-size: 14px;
    line-height: 21px;
    color: var(--lc-ink, #2a4659);
  }
  .lc-picker-list {
    @apply flex-1 overflow-y-auto flex flex-col gap-2 min-h-[120px];
  }
  .lc-picker-note {
    @apply text-sm text-gray-500 py-4 text-center;
    font-family: var(--font-lato);
  }
  .lc-picker-row {
    @apply flex items-center gap-3 border border-gray-100 rounded-md p-2;
  }
  .lc-picker-img {
    @apply w-12 h-12 rounded object-cover flex-shrink-0;
  }
  .lc-picker-info {
    @apply flex-1 min-w-0;
  }
  .lc-picker-brand {
    @apply text-xs text-gray-400 truncate;
    font-family: var(--font-lato);
  }
  .lc-picker-name {
    @apply text-sm font-medium truncate;
    font-family: var(--font-lato);
    color: var(--lc-ink, #2a4659);
  }
  .lc-picker-toggle {
    @apply w-[84px] h-[28px] border border-gray-300 rounded-md text-sm flex-shrink-0;
    font-family: var(--font-lato);
    font-weight: 500;
  }
  .lc-picker-toggle-selected {
    color: var(--lc-success, #00a52f);
    border-color: var(--lc-success, #00a52f);
  }
  .lc-picker-ok {
    @apply w-full h-[40px] rounded-md mt-4;
    background: var(--lc-cta, #fbab45);
    color: var(--lc-ink, #2a4659);
    font-family: var(--font-lato);
    font-weight: 500;
    font-size: 14px;
    line-height: 21px;
  }
  .lc-picker-ok:disabled {
    background: #e4e4e4;
    color: #828282;
  }
</style>
