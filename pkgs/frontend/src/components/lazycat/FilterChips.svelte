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
  <p class="lc-section-title mb-4">Hôm nay Boss nhà bạn cần gì?</p>
  <div class="lc-chips-grid">
    {#each chips as chip}
    <button
      class={active === chip.value ? 'lc-chip-tile-active' : 'lc-chip-tile'}
      style={`--chip-bg: ${homeChipColor(chip)}`}
      on:click={() => select(chip.value)}
    >
      {#if chip.image_url}
        <CdnImage
          src={imageUrl(chip.image_url)}
          alt={chip.label}
          width={80}
          height={80}
          class="lc-chip-img"
        />
      {/if}
      <span class="lc-chip-label">{chip.label}</span>
    </button>
  {/each}
  </div>
</div>
