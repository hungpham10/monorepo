<script lang="ts">
  import { homeChips } from '../lib/homeChips';
  import { imageUrl } from '../lib/images';
  import type { FilterOption } from '../lib/mocks/filters';

  export let onSelect: (value: string) => void = () => {};
  let active = '';

  function select(value: string) {
    active = value;
    onSelect(value);
  }
</script>

<div class="lc-chips-wrap">
  <p class="lc-section-title mb-2">Hôm nay Boss nhà bạn cần gì?</p>
  <div class="lc-chips-grid">
    {#each homeChips as chip}
      <button
        class={active === chip.value ? 'lc-chip-active' : 'lc-chip'}
        on:click={() => select(chip.value)}
      >
        {#if chip.image_url}
          <img src={imageUrl(chip.image_url)} alt={chip.label} class="lc-chip-img" />
        {/if}
        <span class="lc-chip-label">{chip.label}</span>
      </button>
    {/each}
  </div>
</div>

<style>
  .lc-chips-grid {
    @apply grid grid-cols-2 gap-3;
  }

  .lc-chip {
    @apply flex flex-col items-center gap-[8px] border border-gray-200 rounded-md text-text h-[144px] min-w-[164px];
    padding: 16px 0 16px 0;
  }

  .lc-chip-active {
    @apply flex flex-col items-center gap-[8px] border border-primary bg-primary/5 text-text border-primary rounded-md;
    padding: 16px 0 16px 0;
  }

  .lc-chip-img {
    @apply w-[88px] h-[88px] rounded object-cover;
    margin: 0 auto; /* căn giữa, giảm padding trái phải xuống 38px mỗi bên */
  }

  .lc-chip-label {
    @apply text-xs text-center text-text leading-4 max-w-[132px];
    margin: 0 16px;
  }
</style>
