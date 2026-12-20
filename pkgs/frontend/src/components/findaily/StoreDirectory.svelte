<script lang="ts">
  import { formatPrice, type Store } from '../../lib/investing';

  // Port StoreDirectory của finpathvn: dữ liệu đã SSR ở server, island chỉ
  // lọc/tìm phía client (không fetch thêm). Legacy syntax như các island mono.
  export let stores: Store[] = [];
  export let provinces: string[] = [];

  let searchQuery = '';
  let selectedProvince = '';

  $: filtered = stores.filter((s) => {
    const name = (s.name ?? '').toLowerCase();
    const matchesName = name.includes(searchQuery.trim().toLowerCase());
    const storeProvinces = (s.locations ?? []).map((l) => (l.province ?? '').toLowerCase());
    const matchesProvince =
      selectedProvince === '' || storeProvinces.includes(selectedProvince.toLowerCase());
    return matchesName && matchesProvince;
  });

  $: firstPrice = (s: Store) => s.products?.data?.find((p) => p.price) ?? null;
</script>

<div class="mb-10 bg-slate-50 border border-border rounded-3xl p-6 md:p-8">
  <div class="grid md:grid-cols-3 gap-4 items-end">
    <div class="md:col-span-2">
      <label for="store-search" class="block text-xs font-semibold uppercase tracking-wider text-text-secondary mb-2">
        Tìm kiếm tiệm vàng
      </label>
      <input
        id="store-search"
        type="text"
        bind:value={searchQuery}
        placeholder="Nhập tên tiệm vàng (ví dụ: DOJI, SJC, Ancarat...)"
        class="w-full bg-white border border-border rounded-2xl px-4 py-3 outline-none shadow-sm text-sm font-medium focus:border-[var(--lc-primary,#0069A8)]"
      />
    </div>
    <div>
      <label for="province-filter" class="block text-xs font-semibold uppercase tracking-wider text-text-secondary mb-2">
        Lọc theo khu vực
      </label>
      <select
        id="province-filter"
        bind:value={selectedProvince}
        class="w-full bg-white border border-border rounded-2xl px-4 py-3 outline-none shadow-sm text-sm font-semibold cursor-pointer"
      >
        <option value="">Tất cả tỉnh thành ({provinces.length})</option>
        {#each provinces as province}
          <option value={province}>{province}</option>
        {/each}
      </select>
    </div>
  </div>
  {#if searchQuery !== '' || selectedProvince !== ''}
    <div class="mt-4 flex items-center justify-between text-xs text-text-secondary">
      <span>Tìm thấy <strong>{filtered.length}</strong> kết quả phù hợp.</span>
      <button
        type="button"
        class="font-bold hover:underline"
        style="color:var(--lc-primary,#0069A8)"
        on:click={() => { searchQuery = ''; selectedProvince = ''; }}
      >
        Xóa bộ lọc
      </button>
    </div>
  {/if}
</div>

{#if filtered.length > 0}
  <div class="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-6">
    {#each filtered as store (store.id ?? store.name)}
      {@const sample = firstPrice(store)}
      <a
        href={`/gia-vang/${encodeURIComponent(store.name ?? '')}`}
        class="bg-white border border-border rounded-3xl p-6 flex flex-col justify-between gap-4 hover:shadow-lg transition-shadow"
      >
        <div>
          <h3 class="font-black text-lg">{store.name}</h3>
          <p class="text-sm text-text-secondary mt-1">
            {(store.locations ?? []).length} chi nhánh
            {#if store.locations?.[0]?.province}
              · {store.locations[0].province}
            {/if}
          </p>
        </div>
        <div class="text-sm">
          <span class="text-text-secondary">Một sản phẩm:</span>
          <span class="font-mono font-bold">{formatPrice(sample?.price?.sell)}</span>
          <span class="text-text-secondary">đ / lượng</span>
        </div>
      </a>
    {/each}
  </div>
{:else}
  <p class="text-center text-text-secondary py-10">Không tìm thấy tiệm vàng phù hợp.</p>
{/if}
