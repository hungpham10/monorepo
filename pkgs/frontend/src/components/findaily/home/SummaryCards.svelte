<script lang="ts">
  import { onMount } from 'svelte';

  // Port từ thiết kế Figma (frame 2:213 / 2:214): hai thẻ tổng quan Việt Nam
  // / Thế giới. Dữ liệu ban đầu do SSR truyền vào; có thể cập nhật qua custom
  // event `gold-price-update` do poller ở trang chủ phát sau mỗi 30 giây.
  export let initialData: {
    vn: { buy: string; sell: string; diffBuy: string; diffSell: string };
    world: { price: string; diff: string; percent: string; convertedVnd: string };
  };

  let dataVn = { ...initialData.vn };
  let dataWorld = { ...initialData.world };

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
        price: String(worldUpdate.price ?? dataWorld.price),
        diff: String(worldUpdate.diff ?? dataWorld.diff),
        percent: String(worldUpdate.percent ?? dataWorld.percent),
      };
    }
  }

  onMount(() => {
    window.addEventListener('gold-price-update', handleLiveUpdate);
    return () => window.removeEventListener('gold-price-update', handleLiveUpdate);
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
  <div class="surface-card rounded-2xl p-5 relative overflow-hidden bg-white border border-gray-200">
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

    <div class="mt-3">
      <div class="font-serif text-xl leading-tight">Vàng miếng SJC</div>
      <div class="text-[11px] uppercase tracking-wider text-gray-500 mt-1">Triệu đồng/chỉ</div>
    </div>

    <div class="mt-5 grid grid-cols-2 gap-3">
      <div>
        <div class="text-[10px] uppercase tracking-wider text-gray-500">Mua vào</div>
        <div class="font-mono text-xl mt-1 tabular-nums">{dataVn.buy}</div>
      </div>
      <div>
        <div class="text-[10px] uppercase tracking-wider text-gray-500">Bán ra</div>
        <div class="font-mono text-xl mt-1 tabular-nums text-blue-600">{dataVn.sell}</div>
      </div>
    </div>

    <div class="absolute -right-10 -bottom-10 w-32 h-32 rounded-full bg-blue-500/10 blur-2xl"></div>
  </div>

  <!-- World Card -->
  <div class="surface-card rounded-2xl p-5 relative overflow-hidden bg-white border border-gray-200">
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

    <div class="mt-3">
      <div class="font-serif text-xl leading-tight">Vàng thế giới</div>
      <div class="text-[11px] uppercase tracking-wider text-gray-500 mt-1">USD/Ounce</div>
    </div>

    <div class="mt-5 grid grid-cols-2 gap-3">
      <div>
        <div class="text-[10px] uppercase tracking-wider text-gray-500">Giá</div>
        <div class="font-mono text-xl mt-1 tabular-nums">{dataWorld.price}</div>
      </div>
      <div>
        <div class="text-[10px] uppercase tracking-wider text-gray-500">Quy đổi VND</div>
        <div class="font-mono text-xl mt-1 tabular-nums text-blue-600">{dataWorld.convertedVnd || '—'}</div>
      </div>
    </div>

    <div class="absolute -right-10 -bottom-10 w-32 h-32 rounded-full bg-amber-500/10 blur-2xl"></div>
  </div>
</div>
