<script lang="ts">
  import { svelteRegistry } from './registry';

  /** Registry key from the bundle/GraphQL section. */
  export let name: string;
  /** Resolved props (`{ ...content, ...style, apiBase }`). */
  export let props: Record<string, unknown> = {};

  $: entry = svelteRegistry[name];
  $: adapted = entry?.adapt ? entry.adapt(props) : props;
</script>

{#if entry}
  <svelte:component this={entry.Component} {...adapted} />
{:else}
  <!-- Unknown key: drop silently here; SectionRenderer already logged it. -->
  <slot />
{/if}
