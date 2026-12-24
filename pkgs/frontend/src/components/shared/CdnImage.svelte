<script lang="ts">
  import { cdnImage } from '../../lib/images';

  export let src: string;
  export let alt: string;
  export let width: number | string | undefined = undefined;
  export let height: number | string | undefined = undefined;
  export let format: string | undefined = undefined;
  export let quality: number | undefined = undefined;

  const origin = typeof window !== 'undefined' ? window.location.origin : '';
  $: url = cdnImage(src, origin, { width, height, format, quality });
</script>

<img
  {...$$restProps}
  src={url}
  {alt}
  loading="lazy"
  decoding="async"
  width={width ?? undefined}
  height={height ?? undefined}
/>
