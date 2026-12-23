<script lang="ts">
  import { onMount } from 'svelte';
  import { formatGoldUnit } from '../../../lib/investing';

  // Ô giá mua/bán trong bảng giá quốc gia, nghe custom event `gold-price-update`
  // do poller ở trang chủ phát sau mỗi 30 giây.
  export let index: string | number = 0;
  export let productId: number | null = null;
  export let type: 'buy' | 'sell' = 'buy';
  export let initialPrice: number | string = '';
  export let initialDiffPct: number | null = null;
  export let initialYesterday: number | null = null;

  let price = formatGoldUnit(initialPrice);
  let diffPct = initialDiffPct;
  let yesterday = initialYesterday;

  $: isUp = diffPct != null && diffPct > 0;
  $: isDown = diffPct != null && diffPct < 0;
  $: colorClass = isUp ? 'text-emerald-600' : isDown ? 'text-red-600' : 'text-gray-900';
  $: priceColor = type === 'sell' ? colorClass : 'text-gray-900';

  function getColor(val: string): string {
    const s = String(val || '');
    if (s.includes('▲') || s.includes('+')) return 'text-emerald-600';
    if (s.includes('▼') || s.includes('-')) return 'text-red-600';
    return 'text-gray-900';
  }

  function handleLiveUpdate(event: Event) {
    const allUpdates = (event as CustomEvent).detail;
    if (!allUpdates) return;
    const myUpdate = productId != null ? allUpdates[productId] : allUpdates[index];
    if (myUpdate) {
      price = formatGoldUnit(type === 'buy' ? myUpdate.buy : myUpdate.sell);
      diffPct = type === 'buy' ? myUpdate.diffBuyPct : myUpdate.diffSellPct;
    }
  }

  onMount(() => {
    window.addEventListener('gold-price-update', handleLiveUpdate);
    return () => window.removeEventListener('gold-price-update', handleLiveUpdate);
  });
</script>

<div class="flex flex-col items-right justify-center leading-tight mx-auto">
  <div class={`font-medium text-[16px] md:text-[17px] tracking-tight ${priceColor}`}>
    {price}
  </div>
  {#if yesterday != null}
    <div class="text-[10px] md:text-xs text-gray-400 mt-0.5">
      HQ {formatGoldUnit(yesterday)}
    </div>
  {/if}
  {#if diffPct != null}
    <div class={`text-[10px] md:text-xs font-semibold ${getColor(String(diffPct))}`}>
      {diffPct >= 0 ? '▲' : '▼'} ${Math.abs(diffPct).toFixed(2)}%
    </div>
  {:else}
    <div class="text-[10px] md:text-xs text-gray-400">—</div>
  {/if}
</div>
