<script lang="ts">
  // Svelte version (không phải .astro) vì dùng trong GoldPriceTable.svelte.
  // Port từ frame 2:386: sparkline 64×32 từ chuỗi giá 7 ngày.
  // Dữ liệu rỗng / 1 điểm → không vẽ đường.
  export let data: number[] = [];
  export let color = 'text-gray-300';

  const width = 64;
  const height = 32;
  const padding = 4;

  $: points = (() => {
    if (data.length <= 1) return '';
    const max = Math.max(...data);
    const min = Math.min(...data);
    const range = max - min || 1;
    return data
      .map((val, i) => {
        const x = (i / (data.length - 1)) * width;
        const y = height - padding - ((val - min) / range) * (height - 2 * padding);
        return `${x},${y}`;
      })
      .join(' ');
  })();
</script>

<div class="flex flex-col items-center justify-center">
  {#if points}
    <svg
      class={`w-16 h-8 ${color} group-hover:text-emerald-500 transition-colors`}
      viewBox={`0 0 ${width} ${height}`}
    >
      <polyline
        fill="none"
        stroke="currentColor"
        stroke-width="2"
        stroke-linecap="round"
        stroke-linejoin="round"
        points={points}
      ></polyline>
    </svg>
  {/if}
</div>