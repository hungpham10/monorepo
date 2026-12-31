<script lang="ts">
  import { filterStore, toggleFilter, setFilterOpen } from '../../stores/filterStore';
  import { controlForCategory, isPriceCategory, type FilterCategory } from '../../lib/filterTypes';
  import { filterCatalog, loadFilters } from '../../stores/filterCatalogStore';
  import { createApiClient } from '../../lib/api';
  import { imageUrl } from '../../lib/images';
  import CdnImage from '../shared/CdnImage.svelte';

  /** Base API theo tenant; rỗng → FilterPanel tự đọc meta lc-api-base của trang */
  export let apiBase = '';
  const client = apiBase ? createApiClient(apiBase) : undefined;

  // Toàn bộ thông số bộ lọc lấy từ API — chỉ browser (SSR không fetch/không ghi store chung)
  if (typeof window !== 'undefined') loadFilters(false, client);

  function closePanel() {
    setFilterOpen(false);
  }

  // Reactive: khi store đổi, biến `selected` đổi theo và template re-render
  // (gọi `$filterStore` bên trong function KHÔNG tạo dependency cho template).
  $: selected = $filterStore.selected;

  /** Category `single`/giá là khoảng đơn chọn: chọn bucket mới thay bucket cũ. */
  function toggleOption(category: FilterCategory, value: string) {
    if (controlForCategory(category) === 'single' || isPriceCategory(category)) {
      const priceValues = category.options.map((o) => o.value);
      filterStore.update((s) => {
        const without = s.selected.filter((v) => !priceValues.includes(v));
        return { ...s, selected: s.selected.includes(value) ? without : [...without, value] };
      });
    } else {
      toggleFilter(value);
    }
  }
</script>

{#if $filterStore.open}
  <div class="lc-filter-overlay" on:click={closePanel}></div>
  <div class="lc-filter-panel">
    <!-- Header: Figma "Bộ Lọc" 16/600, icon X 24×24, padding ngang 24px -->
    <div class="lc-filter-header">
      <h2 class="lc-filter-title">Bộ Lọc</h2>
      <button class="lc-filter-close" on:click={closePanel} aria-label="Đóng">
        <svg width="24" height="24" viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
          <path d="M6 6L18 18M18 6L6 18" stroke="#6B7280" stroke-width="1.4" stroke-linecap="round" />
        </svg>
      </button>
    </div>
    <div class="lc-filter-body">
      {#if $filterCatalog.loading && $filterCatalog.categories.length === 0}
        <p class="lc-filter-section-title">Đang tải bộ lọc...</p>
      {:else if $filterCatalog.error}
        <div class="lc-filter-error">
          <p class="lc-filter-section-title">Không tải được bộ lọc</p>
          <button class="lc-filter-retry" on:click={() => loadFilters(true)}>Thử lại</button>
        </div>
      {/if}
      {#each $filterCatalog.categories as category, i}
        {#if i > 0}
          <div class="lc-filter-divider"></div>
        {/if}
        <div class="lc-filter-section">
          <!-- Figma: tiêu đề nhóm Lato 400 12px / lh 18px -->
          <p class="lc-filter-section-title">{category.title ?? category.category}</p>
          {#if controlForCategory(category) === 'tiles'}
            <!-- Figma: thương hiệu dạng lưới 4 cột, ô 64×64, gap 12px -->
            <div class="lc-brand-grid">
              {#each category.options as option}
                <button
                  type="button"
                  class={selected.includes(option.value) ? 'lc-brand-tile lc-brand-tile-active' : 'lc-brand-tile'}
                  aria-pressed={selected.includes(option.value)}
                  title={option.label}
                  on:click={() => toggleFilter(option.value)}
                >
                  {#if option.image_url}
                    <CdnImage src={imageUrl(option.image_url)} alt={option.label} class="lc-brand-img" />
                  {:else}
                    <span class="lc-brand-name">{option.label}</span>
                  {/if}
                </button>
              {/each}
            </div>
          {:else}
            <div class="lc-filter-options">
              {#each category.options as option}
                <label class="lc-filter-option">
                  <input
                    type="checkbox"
                    class="lc-filter-checkbox"
                    checked={selected.includes(option.value)}
                    on:change={() => toggleOption(category, option.value)}
                  />
                  <span class="lc-filter-label">{option.label}</span>
                </label>
              {/each}
            </div>
          {/if}
        </div>
      {/each}
    </div>
  </div>
{/if}

<style>
  .lc-filter-overlay {
    @apply fixed inset-0 bg-black/40 z-50;
  }

  /* Panel: drawer dọc — rộng 340px (Figma), cao full màn hình, cuộn bên trong */
  .lc-filter-panel {
    @apply fixed top-0 bottom-0 left-0 z-50 flex flex-col bg-white border-r border-gray-200;
    width: 340px;
  }

  /* Header: padding ngang 24px như Figma */
  .lc-filter-header {
    @apply flex items-center justify-between border-b border-gray-200;
    padding: 12px 24px;
  }

  /* Figma: Lato 600 16px / lh 24px */
  .lc-filter-title {
    @apply text-text;
    font-family: var(--font-lato);
    font-weight: 600;
    font-size: 16px;
    line-height: 24px;
  }

  .lc-filter-close {
    @apply text-gray-400;
    width: 24px;
    height: 24px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .lc-filter-body {
    @apply flex-1 overflow-y-auto;
    padding: 0 24px;
  }

  /* Figma: divider 1px giữa các nhóm */
  .lc-filter-divider {
    height: 1px;
    background: #e5e7eb;
  }

  /* Nhóm cách divider 12px phía trên */
  .lc-filter-section {
    padding: 12px 0;
  }

  /* Figma: tiêu đề nhóm Lato 400 12px / lh 18px, cách checkbox 12px */
  .lc-filter-section-title {
    @apply text-text;
    font-family: var(--font-lato);
    font-weight: 400;
    font-size: 12px;
    line-height: 18px;
    margin-bottom: 12px;
  }

  /* Figma: mỗi dòng 21px, cách nhau 12px (pitch 33px) */
  .lc-filter-options {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .lc-filter-option {
    @apply flex items-center cursor-pointer;
    gap: 8px;
    min-height: 21px;
  }

  /* Figma Checkbox Selected: 16×16, bo 2, nền cam #FBAB45, dấu #2A4659.
     accent-color tô nền khi chọn (trước đây kế thừa màu xanh mặc định). */
  .lc-filter-checkbox {
    @apply w-4 h-4 rounded;
    flex: 0 0 16px;
    accent-color: var(--lc-cta, #fbab45);
  }

  /* Figma: label Lato 400 14px / lh 21px */
  .lc-filter-label {
    @apply text-text;
    font-family: var(--font-lato);
    font-weight: 400;
    font-size: 14px;
    line-height: 21px;
  }


  /* Figma: lưới 4 cột × ô 64×64, gap 12px (18 brand → 5 hàng) */
  .lc-brand-grid {
    display: grid;
    grid-template-columns: repeat(4, 64px);
    gap: 12px;
  }

  .lc-brand-tile {
    @apply flex items-center justify-center bg-gray-50 border border-gray-200 rounded-md text-center overflow-hidden;
    width: 64px;
    height: 64px;
    padding: 4px;
  }

  .lc-brand-tile-active {
    @apply border-primary bg-primary/10;
  }

  .lc-brand-name {
    @apply text-gray-600;
    font-family: var(--font-lato);
    font-weight: 400;
    font-size: 10px;
    line-height: 12px;
    word-break: break-word;
  }

  .lc-brand-tile-active .lc-brand-name {
    @apply text-primary;
  }

  .lc-filter-error {
    @apply flex flex-col items-start;
    gap: 8px;
  }

  .lc-filter-retry {
    @apply text-primary underline;
    font-family: var(--font-lato);
    font-weight: 500;
    font-size: 14px;
    line-height: 21px;
  }
</style>
