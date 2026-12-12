//! Component registry (TypeScript mirror of the Rust allowlist, `docs/10 §3`).
//!
//! Svelte keys map to statically imported islands. Static Astro chrome
//! (`Header`/`Footer`/`EmptyState`) is rendered directly by
//! `SectionRenderer.astro`; only its keys live here (`STATIC_KEYS`).
//! The client never builds an import path from bundle data.

import type { ComponentType } from 'svelte';
import SearchBox from '../../components/SearchBox.svelte';
import FilterChips from '../../components/FilterChips.svelte';
import FeedbackForm from '../../components/FeedbackForm.svelte';
import ProductGrid from '../../components/ProductGrid.svelte';
import FilterPanel from '../../components/FilterPanel.svelte';
import CompareBar from '../../components/CompareBar.svelte';
import type { Hydration } from '../bundle';

export interface RegistryEntry {
  Component: ComponentType;
  hydration: Hydration;
  /** Translate resolved `content` keys to the component's own prop names. */
  adapt?: (props: Record<string, unknown>) => Record<string, unknown>;
}

function withBase(props: Record<string, unknown>): Record<string, unknown> {
  return { ...props };
}

export const svelteRegistry: Record<string, RegistryEntry> = {
  SearchHero: {
    Component: SearchBox,
    hydration: 'load',
    adapt: (p) => ({
      placeholder: p.placeholder,
      submitTo: p.submit_to,
      showFilter: p.show_filter ?? false,
      apiBase: p.apiBase ?? '',
    }),
  },
  FilterChips: {
    Component: FilterChips,
    hydration: 'load',
    adapt: (p) => {
      const items = Array.isArray(p.items) && (p.items as unknown[]).length > 0 ? p.items : undefined;
      const selected = Array.isArray(p.selected) ? p.selected : [];
      return { items, selected };
    },
  },
  FeedbackForm: {
    Component: FeedbackForm,
    hydration: 'visible',
    adapt: (p) => ({
      heading: p.heading,
      subtitle: p.subtitle,
      placeholder: p.placeholder,
      cta: p.cta,
      apiBase: p.apiBase ?? '',
    }),
  },
  ProductGrid: {
    Component: ProductGrid,
    hydration: 'visible',
    adapt: (p) => ({
      initialProducts: p.items ?? [],
      initialTotal: typeof p.total === 'number' ? p.total : undefined,
      apiBase: p.apiBase ?? '',
    }),
  },
  FilterPanel: {
    Component: FilterPanel,
    hydration: 'load',
    adapt: (p) => withBase({ apiBase: p.apiBase ?? '' }),
  },
  CompareBar: {
    Component: CompareBar,
    hydration: 'idle',
    adapt: (p) => withBase({ apiBase: p.apiBase ?? '' }),
  },
};

export const STATIC_KEYS = ['Header', 'Footer', 'EmptyState'] as const;

/** Every key the client can render (mirrors the Rust registry). */
export function registeredKeys(): string[] {
  return [...Object.keys(svelteRegistry), ...STATIC_KEYS];
}

export function isRegistered(key: string): boolean {
  return key in svelteRegistry || (STATIC_KEYS as readonly string[]).includes(key);
}
