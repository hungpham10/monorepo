<script lang="ts">
  import { imageUrl } from '../../lib/images';
  import CdnImage from '../shared/CdnImage.svelte';

  /**
   * Chip home là dữ liệu từ bundle/GraphQL (`content.items`): mỗi item khai
   * đích điều hướng tường minh bằng `query` (vd `type=wet,treat` /
   * `health_need=kidney`). Không có items → không render gì (không fallback
   * hardcode ở FE).
   */
  export interface HomeChipItem {
    label: string;
    value: string;
    image_url?: string;
    /** Màu nền chip từ dữ liệu; `color` là tên cũ tương đương `bg`. */
    bg?: string;
    color?: string;
    fg?: string;
    /** Query đích tới /search, vd `health_need=kidney`. */
    query?: string;
  }

  // Không truyền function qua Astro island được (props phải serialize):
  // có onSelect (test/host) thì gọi; ngược lại tự điều hướng sang /search.
  export let onSelect: ((value: string) => void) | undefined = undefined;
  /** Render GraphQL/bundle `content.items`. */
  export let items: HomeChipItem[] | undefined = undefined;
  /** Render GraphQL `content.selected` — chip active ban đầu. */
  export let selected: string[] = [];
  let active = selected[0] ?? '';

  function chipBg(chip: HomeChipItem): string {
    return chip.bg ?? chip.color ?? '#FCF0DD';
  }

  function select(chip: HomeChipItem) {
    active = chip.value;
    if (onSelect) {
      onSelect(chip.value);
      return;
    }
    if (typeof window !== 'undefined') {
      const qs = chip.query ? `?${chip.query}` : '';
      window.location.assign(`/search${qs}`);
    }
  }
</script>

{#if items && items.length > 0}
<div class="lc-chips-wrap">
  <p class="lc-section-title mb-4">Hôm nay Boss nhà bạn cần gì?</p>
  <div class="lc-chips-grid">
    {#each items as chip}
    <button
      class={active === chip.value ? 'lc-chip-tile-active' : 'lc-chip-tile'}
      style={`--chip-bg: ${chipBg(chip)}`}
      on:click={() => select(chip)}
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
{/if}
