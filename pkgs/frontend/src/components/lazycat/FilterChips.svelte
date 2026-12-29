<script lang="ts">
  import { homeChipColor, homeChips, homeChipSearchQuery } from '../../lib/homeChips';
  import { imageUrl } from '../../lib/images';
  import CdnImage from '../shared/CdnImage.svelte';
  import type { FilterOption } from '../../lib/mocks/filters';

  // Không truyền function qua Astro island được (props phải serialize):
  // có onSelect (test/host) thì gọi; ngược lại tự điều hướng sang /search.
  export let onSelect: ((value: string) => void) | undefined = undefined;
  /** Render GraphQL `content.items`; rỗng/undefined → home chips mặc định (Figma). */
  export let items: HomeChip[] | undefined = undefined;
  /** Render GraphQL `content.selected` — chip active ban đầu. */
  export let selected: string[] = [];
  let active = selected[0] ?? '';
  $: chips = items && items.length > 0 ? items : homeChips;

  function select(value: string) {
    active = value;
    if (onSelect) {
      onSelect(value);
      return;
    }
    if (typeof window !== 'undefined') {
      window.location.assign(`/search${homeChipSearchQuery(value)}`);
    }
  }
</script>

<div class="lc-chips-wrap">
  <p class="lc-section-title mb-2">Hôm nay Boss nhà bạn cần gì?</p>
  <div class="lc-chips-grid">
    {#each chips as chip}
    <button
      class={active === chip.value ? 'lc-chip-active' : 'lc-chip'}
      style={`--chip-bg: ${homeChipColor(chip)}`}
      on:click={() => select(chip.value)}
    >
      {#if chip.image_url}
        <CdnImage
          src={imageUrl(chip.image_url)}
          alt={chip.label}
          width={120}
          height={120}
          class="lc-chip-img"
        />
      {/if}
      <span class="lc-chip-label">{chip.label}</span>
    </button>
  {/each}
  </div>
</div>

<style>
  .lc-chips-grid {
    @apply grid grid-cols-2 gap-3;
    /* Padding thay cho margin để không collapse với mb-2 của tiêu đề. */
    padding: 16px 0;
  }

  .lc-chip {
    @apply flex flex-col items-center justify-center gap-[8px] border border-gray-200 rounded-md text-text min-h-[184px] min-w-[164px];
    padding: 16px 0 16px 0;
    background: var(--chip-bg, var(--lc-cream, #fcf0dd));
  }

  .lc-chip-active {
    @apply flex flex-col items-center justify-center gap-[8px] border border-primary text-text rounded-md min-h-[184px] min-w-[164px];
    padding: 16px 0 16px 0;
    background: var(--chip-bg, var(--lc-cream, #fcf0dd));
  }

  /* Figma: label Lato 600 16px / lh 24px */
  .lc-chip-label {
    @apply text-center text-text max-w-[132px];
    margin: 0 16px;
    font-family: var(--font-lato);
    font-weight: 600;
    font-size: 16px;
    line-height: 24px;
  }
</style>
