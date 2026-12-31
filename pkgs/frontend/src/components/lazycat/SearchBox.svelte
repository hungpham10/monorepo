<script lang="ts">
  import { onDestroy } from 'svelte';
  import { createApiClient, fetchProducts, fetchSearch, type SearchParams, type ProductsParams } from '../../lib/api';
  import { searchStore } from '../../stores/searchStore';
  import {
    filterStore,
    toggleFilter,
    clearAllFilters,
    setFilterOpen,
    parseFilterQuery,
    selectedFromQuery,
    serializeFilterQuery,
    type FilterQueryParams,
  } from '../../stores/filterStore';
  import { filterCatalog, loadFilters } from '../../stores/filterCatalogStore';
  import type { FilterCategory } from '../../lib/filterTypes';
  import {
    labelFor,
    priceRangeFor,
    optionForValue,
    categoryForParam,
    searchPageUrl,
    selectedByCategory,
    mergeUrlFilters,
    activeSelectionForDisplay,
    paramsFromSelection,
    chipTone,
  } from '../../lib/filterLogic';
  import { paramForCategory, isPriceCategory, KNOWN_FILTER_PARAMS } from '../../lib/filterTypes';
  import FilterPanel from './FilterPanel.svelte';

  /** Chỉ trang /search mới hiện nút Lọc + panel lọc */
  export let showFilter = false;
  /** Base API theo tenant (`/api/<slug>/v1`); rỗng → đọc meta lc-api-base của trang */
  export let apiBase = '';
  /**
   * Đường dẫn trang kết quả (vd `/search`): khi đặt, submit điều hướng sang
   * đó kèm query/filter thay vì tìm tại chỗ (home theo Figma).
   */
  export let submitTo = '';
  /** Screen/bundle có thể gửi `submit_to` (snake_case) thay vì `submitTo`. */
  export let submit_to = '';
  /** Placeholder ô tìm kiếm (render GraphQL `content.placeholder`; mặc định Figma). */
  export let placeholder = 'Nhập tên hạt, pate...';

  let query = '';
  let loading = false;

  // SSR không được gọi API / ghi store (store dùng chung giữa các request trên cùng process).
  const browser = typeof window !== 'undefined';
  const client = apiBase ? createApiClient(apiBase) : undefined;

  // Param↔category suy từ catalog backend cấp (`cat.param`); trước khi catalog
  // load dùng fallback canonical duy nhất ở filterTypes.
  function filterKeys(cats: FilterCategory[] = []): string[] {
    return [
      ...new Set([
        ...KNOWN_FILTER_PARAMS,
        ...cats.map((c) => paramForCategory(c)),
      ]),
    ];
  }

  /** Param lọc từ URL (bỏ `q`) — nguồn giữ giá trị lạ/composite như sensitive. */
  function urlFilterParams(): FilterQueryParams {
    const params = parseFilterQuery(window.location.search);
    const out: FilterQueryParams = {};
    for (const key of filterKeys()) {
      if (params[key]) out[key] = params[key];
    }
    return out;
  }

  /** Chỉ giữ URL param có chứa value catalog chưa biết (vd health_need=sensitive). */
  function paramsToExtras(params: FilterQueryParams, known: Set<string>): FilterQueryParams {
    const extras: FilterQueryParams = {};
    for (const [key, raw] of Object.entries(params)) {
      if (key === 'q' || !raw) continue;
      const vals = raw.split(',').map((v) => v.trim()).filter(Boolean);
      if (vals.some((v) => !known.has(v))) extras[key] = vals.join(',');
    }
    return extras;
  }

  // URL extras: giữ param lọc không có trong catalog (hoặc tổ hợp có value lạ)
  // để chip active, URL sync và request API không bị mất sau khi catalog load.
  let urlExtras: FilterQueryParams = browser ? urlFilterParams() : {};

  function categoryForValue(value: string, cats: FilterCategory[]): string | undefined {
    for (const cat of cats ?? []) {
      if (cat.options.some((o) => o.value === value)) return cat.category;
    }
    return undefined;
  }

  function clearExtrasForChangedSelection(
    prev: string[],
    next: string[],
    cats: FilterCategory[],
  ) {
    const changed = [
      ...prev.filter((v) => !next.includes(v)),
      ...next.filter((v) => !prev.includes(v)),
    ];
    if (!changed.length) return;
    const catsToClear = new Set(
      changed.map((v) => categoryForValue(v, cats)).filter((c): c is string => Boolean(c)),
    );
    if (!catsToClear.size) return;
    const nextExtras: FilterQueryParams = {};
    let dirty = false;
    for (const key of Object.keys(urlExtras)) {
      const val = urlExtras[key];
      if (!val) continue;
      if (catsToClear.has(categoryForParam(key, cats) ?? '')) {
        dirty = true;
        continue;
      }
      nextExtras[key] = val;
    }
    if (dirty) urlExtras = nextExtras;
  }

  // --- Tự áp filter trên /search -----------------------------------------
  // Sau khi hydrate URL + chạy search đầu, mọi thay đổi `selected` (tick
  // checkbox, bỏ chip, Xoá lọc) tự chạy lại search (debounce). Không còn
  // filter/không q → fetchProducts({}) hiển thị tất cả sản phẩm.
  let autoApply = false;
  let applyTimer: ReturnType<typeof setTimeout> | undefined;
  let lastSelectedKey = '';
  let lastSelected: string[] = [];
  // Chống race: chỉ response mới nhất được ghi vào store.
  let requestId = 0;

  // Chip active hiển thị gồm cả giá trị URL chưa có trong catalog vocabulary
  // (vd health_need=appetite): người dùng thấy VÌ SAO kết quả rỗng thay vì
  // trông như "không lọc nào". Giá trị catalog ưu tiên, URL bổ sung phần lạ.
  // SSR không có window → dùng '' (chip render sau hydrate, client-side).
  $: activeChips = activeSelectionForDisplay(
    $filterStore.selected,
    urlExtras,
    $filterCatalog.categories ?? [],
  );

  let unsubFilter: (() => void) | undefined;
  if (showFilter && browser) {
    unsubFilter = filterStore.subscribe((s) => {
      if (!autoApply) return;
      const key = s.selected.join(',');
      if (key === lastSelectedKey) return;
      clearExtrasForChangedSelection(
        lastSelected,
        s.selected,
        $filterCatalog.categories ?? [],
      );
      lastSelected = [...s.selected];
      lastSelectedKey = key;
      clearTimeout(applyTimer);
      applyTimer = setTimeout(() => void runSearch(), 250);
    });
  }
  onDestroy(() => {
    unsubFilter?.();
    clearTimeout(applyTimer);
  });

  // Tải bộ lọc ngay khi khởi tạo (chỉ browser) — không dùng onMount (gây lỗi hydration của island)
  if (showFilter && browser) {
    // Đọc ?q= từ URL để reload/share giữ truy vấn (F2.3).
    const initial = parseFilterQuery(window.location.search);
    if (initial.q) query = initial.q;
    loadFilters(false, client).then(() => {
      // Đọc filter từ URL sau khi catalog có vocabulary để map sang selected.
      const cats = $filterCatalog.categories ?? [];
      const params = parseFilterQuery(window.location.search, cats);
      const knownSet = new Set(cats.flatMap((c) => c.options.map((o) => o.value)));
      const picked = selectedFromQuery(params, cats);
      if (picked.length > 0) {
        filterStore.update((s) => ({ ...s, selected: [...new Set([...s.selected, ...picked])] }));
      }
      urlExtras = paramsToExtras(params, knownSet);
      lastSelected = [...$filterStore.selected];
      lastSelectedKey = $filterStore.selected.join(',');
      // /search luôn tự chạy lần đầu: có q/filter → kết quả lọc; trống →
      // tất cả sản phẩm (đúng Figma "N Sản phẩm"). Xong mới bật autoApply
      // để thay đổi filter sau đó tự tính lại.
      void runSearch().finally(() => {
        autoApply = true;
      });
    });
  }

  // Đồng bộ URL (debounce 250ms): filter/q đổi → replaceState, không reload trang.
  let urlTimer: ReturnType<typeof setTimeout> | undefined;
  function syncUrlSoon() {
    if (!browser) return;
    clearTimeout(urlTimer);
    urlTimer = setTimeout(() => {
      const cats = $filterCatalog.categories ?? [];
      const params = paramsFromSelection(query, $filterStore.selected, cats) as FilterQueryParams;
      const byCat = selectedByCategory($filterStore.selected, cats);
      const nextExtras: FilterQueryParams = {};
      for (const key of Object.keys(urlExtras)) {
        const extra = urlExtras[key];
        if (!extra) continue;
        const catKey = categoryForParam(key, cats) ?? key;
        const chosen = byCat[catKey] ?? [];
        const extraVals = extra.split(',').map((v) => v.trim()).filter(Boolean);
        if (!chosen.length) {
          params[key] = extra;
          nextExtras[key] = extra;
        } else if (extraVals.some((v) => chosen.includes(v))) {
          // Composite URL (type=wet,treat): giữ value lạ khi vẫn cùng nhóm.
          const baseVals = params[key] ? params[key]!.split(',') : chosen;
          params[key] = [...new Set([...baseVals, ...extraVals])].join(',');
          nextExtras[key] = extra;
        }
      }
      window.history.replaceState(
        null,
        '',
        `${window.location.pathname}${serializeFilterQuery(params)}`,
      );
      if (JSON.stringify(nextExtras) !== JSON.stringify(urlExtras)) {
        urlExtras = nextExtras;
      }
    }, 250);
  }

  /** Tìm tại chỗ (trang /search): filter đi thẳng lên server, dùng total. */
  async function runSearch() {
    const cats = $filterCatalog.categories ?? [];
    // Filter đi thẳng lên server (total đúng); client không lọc lại.
    const byCat = selectedByCategory($filterStore.selected, cats);
    // URL có tham số lọc mà catalog không có trong từ vựng (vd health_need=
    // giá trị chưa seed) thì vẫn phải gửi lên server để lọc đúng, thay vì
    // rơi về danh sách không lọc.
    mergeUrlFilters(byCat, urlExtras, cats);
    // Generic theo catalog: param từ backend; category giá dịch sang
    // price_min/price_max bằng min/max của option đã chọn.
    const common: Record<string, unknown> = {};
    const handled = new Set<string>();
    for (const cat of cats) {
      const vals = byCat[cat.category];
      if (!vals?.length) continue;
      handled.add(cat.category);
      if (isPriceCategory(cat)) {
        const range = priceRangeFor(vals[0], cats);
        common.price_min = range?.min;
        common.price_max = range?.max;
      } else {
        common[paramForCategory(cat)] = vals;
      }
    }
    // URL extras thuộc category catalog chưa có: gửi theo param canonical.
    for (const [catKey, vals] of Object.entries(byCat)) {
      if (handled.has(catKey) || !vals.length) continue;
      const param = catKey === 'product_type' ? 'type' : catKey;
      if (param === 'price') {
        const range = priceRangeFor(vals[0], cats);
        common.price_min = range?.min;
        common.price_max = range?.max;
      } else {
        common[param] = vals;
      }
    }
    const myId = ++requestId;
    loading = true;
    try {
      // Có từ khóa → /v1/search; chỉ lọc (chip/link không kèm q) → /v1/products.
      const res = query.trim()
        ? await fetchSearch({ q: query, ...common } as SearchParams, client)
        : await fetchProducts(common as ProductsParams, client);
      if (myId !== requestId) return; // response cũ, đã có request mới hơn
      const items = res.items || [];
      searchStore.update(() => ({
        results: items,
        searched: true,
        total: typeof res.total === 'number' ? res.total : items.length,
      }));
      syncUrlSoon();
    } catch (e) {
      if (myId !== requestId) return;
      searchStore.update(() => ({ results: [], searched: true, total: 0 }));
    } finally {
      loading = false;
    }
  }

  async function handleSearch() {
    // Home: điều hướng sang trang kết quả (Figma) thay vì tìm tại chỗ.
    if (submitTo) {
      if (!query.trim()) return;
      if (browser) {
        window.location.assign(
          searchPageUrl(submitTo, query, $filterStore.selected, $filterCatalog.categories ?? []),
        );
      }
      return;
    }
    // Ngoài chế độ /search (showFilter), ô trống thì không tìm; trên
    // /search bấm Tìm Kiếm khi trống → hiển thị tất cả sản phẩm.
    if (!showFilter && !query.trim() && $filterStore.selected.length === 0) return;
    await runSearch();
  }

  function handleKeydown(e: KeyboardEvent) {
    if (e.key === 'Enter') {
      handleSearch();
    }
  }

  function toggleFilterPanel() {
    setFilterOpen(!$filterStore.open);
  }

  function removeActiveFilter(value: string) {
    let extrasChanged = false;
    const nextExtras: FilterQueryParams = {};
    for (const key of Object.keys(urlExtras)) {
      const raw = urlExtras[key];
      if (!raw) continue;
      const vals = raw.split(',').map((v) => v.trim()).filter(Boolean);
      const remaining = vals.filter((v) => v !== value);
      if (remaining.length !== vals.length) extrasChanged = true;
      if (remaining.length) nextExtras[key] = remaining.join(',');
    }
    if (extrasChanged) urlExtras = nextExtras;
    if ($filterStore.selected.includes(value)) {
      toggleFilter(value);
    } else {
      lastSelectedKey = $filterStore.selected.join(',');
      void runSearch();
    }
  }

  function clearAll() {
    const hadSelected = $filterStore.selected.length > 0;
    clearAllFilters();
    urlExtras = {};
    lastSelected = [];
    if (browser) {
      // Xoá lọc phải xoá cả param trong URL, nếu không activeChips (đọc URL)
      // vẫn còn value lạ và chip không mất.
      const url = new URL(window.location.href);
      for (const key of filterKeys($filterCatalog.categories ?? [])) {
        url.searchParams.delete(key);
      }
      window.history.replaceState(null, '', url.toString());
      lastSelectedKey = '';
      if (!hadSelected) void runSearch();
    }
  }
</script>

<div class="lc-search-wrap">
  <!-- Home (Figma 3826:864): heading 345×63. Trang /search (3826:1076) bắt đầu
       bằng field + Lọc, nên không lặp heading ở đây. -->
  {#if !showFilter}
    <p class="lc-search-heading">Tìm thức ăn chuẩn dinh dưỡng nhất cho mèo của bạn</p>
  {/if}

  <!-- Search field container (345×40 at y=243): field + Lọc button side by side -->
  <div class="lc-search-field-wrap">
    <div class="lc-search-input-wrap">
      <svg
        width="20"
        height="20"
        viewBox="0 0 20 20"
        fill="none"
        xmlns="http://www.w3.org/2000/svg"
      >
        <circle cx="9" cy="9" r="6" stroke="#6B7280" stroke-width="1.4" />
        <line
          x1="13.5"
          y1="13.5"
          x2="17"
          y2="17"
          stroke="#6B7280"
          stroke-width="1.4"
          stroke-linecap="round"
        />
      </svg>
      <input
        class="lc-search-input"
        type="search"
        aria-label="Tìm kiếm sản phẩm"
        placeholder={placeholder}
        bind:value={query}
        on:keydown={handleKeydown}
        on:input={syncUrlSoon}
      />
    </div>
    {#if showFilter}
      <!-- Nút Lọc (Figma Outline 80×40): icon signal-high 24×24 + chữ 14/21 -->
      <button class="lc-search-outline-btn" on:click={toggleFilterPanel} disabled={loading}>
        <svg width="24" height="24" viewBox="0 0 24 24" fill="none" aria-hidden="true">
          <path
            d="M10 17.5h4M8 12.5h8M6 7.5h12"
            stroke="#2A4659"
            stroke-width="2"
            stroke-linecap="round"
          />
        </svg>
        Lọc
      </button>
    {/if}
  </div>

  <!-- Chip active row + Xoá lọc (Figma rel(24,209)) — chỉ trang search -->
  {#if showFilter && activeChips.length > 0}
    <div class="lc-chip-row">
      {#each activeChips as value}
        <span
          class="lc-chip-active"
          style={`--chip-bg: ${chipTone(value, $filterCatalog.categories ?? []).bg}; --chip-fg: ${chipTone(value, $filterCatalog.categories ?? []).fg}`}
        >
          {labelFor(value, $filterCatalog.categories)}
          <button class="lc-chip-remove" on:click={() => removeActiveFilter(value)} aria-label="Bỏ lọc">
            <svg width="12" height="12" viewBox="0 0 12 12" fill="none" aria-hidden="true">
              <path
                d="M2.5 2.5l7 7M9.5 2.5l-7 7"
                stroke="currentColor"
                stroke-width="2"
                stroke-linecap="round"
              />
            </svg>
          </button>
        </span>
      {/each}
      <span class="lc-chip-clear" on:click={clearAll} role="button" tabindex="0" on:keydown={(e) => e.key === 'Enter' && clearAll()}>Xoá lọc</span>
    </div>
  {/if}

  {#if showFilter}
    <FilterPanel {apiBase} />
  {/if}

  {#if !showFilter}
    <div class="lc-search-field-wrap">
      <!-- Home: nút Tìm Kiếm đầy đủ chiều rộng dưới field (345×37 at y=299).
           Trang /search (showFilter) không có nút này theo Figma; submit bằng Enter. -->
      <button class="lc-search-main-btn" on:click={handleSearch} disabled={loading}>
        {loading ? 'Đang tìm...' : 'Tìm Kiếm'}
      </button>
    </div>
  {/if}

  <!-- Trang /search: ProductGrid đã hiển thị tổng + empty state duy nhất;
       không lặp thêm khối empty state ở đây. -->
  {#if browser && $searchStore.searched && !showFilter}
    <div class="mt-4">
      {#if $searchStore.results.length === 0}
        {#if query.trim() || activeChips.length > 0}
          <p class="lc-text-subtle">Chưa tìm thấy loại hạt/pâté bạn cần?</p>
        {:else}
          <p class="lc-text-subtle">Chưa có sản phẩm nào.</p>
        {/if}
      {:else}
        <p class="lc-text-subtle mb-2">Kết quả tìm kiếm</p>
      {/if}
    </div>
  {/if}

</div>

<style>
  /* Figma 3844:4072: hàng chip cách field 16px, chip 24px cao, cách nhau 12px */
  .lc-chip-row {
    @apply flex flex-wrap items-center gap-x-3 gap-y-2;
    margin-top: 16px;
  }

  /* Figma chip lọc: nền/chữ theo category, Lato 400 12px / lh 18px, padding 3/12 */
  .lc-chip-active {
    @apply inline-flex items-center gap-[2px] h-[24px] rounded-full;
    padding: 3px 12px;
    background: var(--chip-bg, #f3f4f6);
    color: var(--chip-fg, #2a4659);
    font-family: var(--font-lato);
    font-weight: 400;
    font-size: 12px;
    line-height: 18px;
  }

  .lc-chip-remove {
    @apply inline-flex items-center justify-center bg-transparent p-0;
    width: 12px;
    height: 12px;
    border: 0;
    color: inherit;
  }

  /* Figma: "Xoá lọc" Lato 500 14px / lh 21px cam #E0830D, gạch chân */
  .lc-chip-clear {
    @apply ml-auto cursor-pointer;
    color: #e0830d;
    font-family: var(--font-lato);
    font-weight: 500;
    font-size: 14px;
    line-height: 21px;
    text-decoration: underline;
    text-underline-offset: 2px;
  }
</style>
