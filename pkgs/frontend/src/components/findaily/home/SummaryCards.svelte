<script lang="ts">
  import { onMount } from 'svelte';
  import { buildWorldSummary, type WorldGoldSummary } from '../../../lib/findaily-home';

  // Port từ thiết kế Figma (frame 2:213 / 2:214): hai thẻ tổng quan Việt Nam
  // / Thế giới. Dữ liệu ban đầu do SSR truyền vào; thẻ Thế giới cập nhật
  // realtime qua SSE api-map (SimpleFX XAUUSD), đồng thời vẫn nghe custom
  // event `gold-price-update` cho poller giá VN.
  export let slug = 'findaily';
  export let initialData: {
    vn: { buy: string; sell: string; diffBuy: string; diffSell: string };
    world: WorldGoldSummary;
  };

  let dataVn = { ...initialData.vn };
  let dataWorld: WorldGoldSummary = { ...initialData.world };

  function handleLiveUpdate(event: Event) {
    const allUpdates = (event as CustomEvent).detail;
    if (!allUpdates) return;
    const vnUpdate = allUpdates.vn;
    if (vnUpdate && !vnUpdate.error) {
      dataVn = {
        ...dataVn,
        buy: String(vnUpdate.buy ?? dataVn.buy),
        sell: String(vnUpdate.sell ?? dataVn.sell),
        diffBuy: String(vnUpdate.diffBuy ?? dataVn.diffBuy),
        diffSell: String(vnUpdate.diffSell ?? dataVn.diffSell),
      };
    }
    const worldUpdate = allUpdates.world;
    if (worldUpdate && !worldUpdate.error) {
      dataWorld = {
        ...dataWorld,
        ...buildWorldSummary(
          worldUpdate.price,
          worldUpdate.prevClose ?? initialData.world.prevClose,
          worldUpdate.usdRate ?? initialData.world.usdRate,
        ),
      };
    }
  }

  function connectWorldQuotes(): EventSource | null {
    if (typeof EventSource === 'undefined') return null;
    const url =
      `/api/${encodeURIComponent(slug)}/v2/investing/api-map/` +
      `simplefx-xauusd-quotes?symbol=${encodeURIComponent('XAUUSD')}`;
    const source = new EventSource(url);
    source.onmessage = (event) => {
      try {
        const quote = JSON.parse(event.data) as { s?: string; b?: number; a?: number };
        if (quote.s && quote.s !== 'XAUUSD') return;
        const price = Number(quote.b ?? quote.a);
        if (!Number.isFinite(price) || price <= 0) return;
        dataWorld = {
          ...dataWorld,
          ...buildWorldSummary(
            price,
            initialData.world.prevClose,
            initialData.world.usdRate,
          ),
        };
      } catch {
        /* ignore malformed SSE frame */
      }
    };
    return source;
  }

  onMount(() => {
    window.addEventListener('gold-price-update', handleLiveUpdate);
    const source = connectWorldQuotes();
    return () => {
      window.removeEventListener('gold-price-update', handleLiveUpdate);
      source?.close();
    };
  });

  function getColor(val: string): string {
    const s = String(val || '');
    if (s.includes('▲') || s.includes('+')) return 'text-emerald-600';
    if (s.includes('▼') || s.includes('-')) return 'text-red-600';
    return 'text-gray-500';
  }
</script>

<div class="grid grid-cols-1 md:grid-cols-2 gap-4">
  <!-- Việt Nam Card -->
  <div class="surface-card rounded-2xl p-4 relative overflow-hidden bg-white border border-gray-200">
    <div class="flex items-center justify-between">
      <span class="text-[10px] uppercase tracking-[0.18em] text-blue-600 font-semibold flex items-center gap-1.5">
        <svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="w-4 h-4">
          <path d="M13.744 17.736a6 6 0 1 1-7.48-7.48"></path>
          <path d="M15 6h1v4"></path>
          <path d="m6.134 14.768.866-.5 2 3.464"></path>
          <circle cx="16" cy="8" r="6"></circle>
        </svg>
        Việt Nam
      </span>
      <span class={`text-xs font-semibold ${getColor(dataVn.diffSell)}`}>{dataVn.diffSell}</span>
    </div>

    <div class="mt-2">
      <div class="font-serif text-xl leading-tight">Vàng miếng SJC</div>
      <div class="text-xs uppercase tracking-wider text-gray-500 mt-1">Triệu đồng/chỉ</div>
    </div>

    <div class="mt-3 grid grid-cols-2 gap-3">
      <div>
        <div class="text-[10px] uppercase tracking-wider text-gray-500">Mua vào</div>
        <div class="font-mono text-xl mt-1 tabular-nums">{dataVn.buy}</div>
      </div>
      <div>
        <div class="text-[10px] uppercase tracking-wider text-gray-500">Bán ra</div>
        <div class="font-mono text-xl mt-1 tabular-nums text-blue-600">{dataVn.sell}</div>
      </div>
    </div>

    <div class="absolute -right-8 -bottom-8 w-24 h-24 rounded-full bg-blue-500/10 blur-2xl"></div>
  </div>

  <!-- World Card -->
  <div class="surface-card rounded-2xl p-4 relative overflow-hidden bg-white border border-gray-200">
    <div class="flex items-center justify-between">
      <span class="text-[10px] uppercase tracking-[0.18em] text-amber-600 font-semibold flex items-center gap-1.5">
        <svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="w-4 h-4">
          <path d="M21.54 15H17a2 2 0 0 0-2 2v4.54"></path>
          <path d="M7 3.34V5a3 3 0 0 0 3 3a2 2 0 0 1 2 2c0 1.1.9 2 2 2a2 2 0 0 0 2-2c0-1.1.9-2 2-2h3.17"></path>
          <path d="M11 21.95V18a2 2 0 0 0-2-2a2 2 0 0 1-2-2v-1a2 2 0 0 0-2-2H2.05"></path>
          <circle cx="12" cy="12" r="10"></circle>
        </svg>
        Thế giới
      </span>
      <span class={`text-xs font-semibold ${getColor(dataWorld.diff)}`}>{dataWorld.percent}</span>
    </div>

    <div class="mt-2">
      <div class="font-serif text-xl leading-tight">Vàng thế giới</div>
      <div class="text-xs uppercase tracking-wider text-gray-500 mt-1">USD/Ounce</div>
    </div>

    <div class="mt-3 grid grid-cols-2 gap-3">
      <div>
        <div class="text-[10px] uppercase tracking-wider text-gray-500">Giá</div>
        <div class="font-mono text-xl mt-1 tabular-nums">{dataWorld.price}</div>
      </div>
      <div>
        <div class="text-[10px] uppercase tracking-wider text-gray-500">Quy đổi VND</div>
        <div class="font-mono text-xl mt-1 tabular-nums text-blue-600">{dataWorld.convertedVnd || '—'}</div>
      </div>
    </div>

    <div class="absolute -right-8 -bottom-8 w-24 h-24 rounded-full bg-amber-500/10 blur-2xl"></div>
  </div>
</div>
