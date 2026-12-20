//! Component registry (TypeScript mirror of the Rust allowlist, `docs/10 §3`).
//!
//! Svelte keys map to statically imported islands. Static Astro chrome
//! (`Header`/`Footer`/`EmptyState`) is rendered directly by
//! `SectionRenderer.astro`; only its keys live here (`STATIC_KEYS`).
//! The client never builds an import path from bundle data.

import type { ComponentType } from 'svelte';
import SearchBox from '../../components/lazycat/SearchBox.svelte';
import FilterChips from '../../components/lazycat/FilterChips.svelte';
import FeedbackForm from '../../components/lazycat/FeedbackForm.svelte';
import ProductGrid from '../../components/lazycat/ProductGrid.svelte';
import FilterPanel from '../../components/lazycat/FilterPanel.svelte';
import CompareBar from '../../components/lazycat/CompareBar.svelte';
import StoreDirectory from '../../components/findaily/StoreDirectory.svelte';
import CandleChart from '../../components/findaily/CandleChart.svelte';
import ExchangeRateTable from '../../components/findaily/ExchangeRateTable.svelte';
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

function slugFromApiBase(apiBase: unknown): string {
  const m = typeof apiBase === 'string' ? apiBase.match(/^\/api\/([a-z0-9-]+)\//) : null;
  return m ? m[1] : '';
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
  // -- findaily (investing) --
  GoldStoreDirectory: {
    Component: StoreDirectory,
    hydration: 'visible',
    adapt: (p) => ({
      stores: Array.isArray(p.stores) ? p.stores : [],
      provinces: Array.isArray(p.provinces) ? p.provinces : [],
    }),
  },
  GoldCandleChart: {
    Component: CandleChart,
    hydration: 'load',
    adapt: (p) => ({
      slug: slugFromApiBase(p.apiBase),
      broker: typeof p.broker === 'string' ? p.broker : 'simplefx',
      symbol: typeof p.symbol === 'string' ? p.symbol : 'XAUUSD',
      resolution: typeof p.resolution === 'string' ? p.resolution : '1H',
      initialCandles: Array.isArray(p.initialCandles) ? p.initialCandles : [],
    }),
  },
  ExchangeRateTable: {
    Component: ExchangeRateTable,
    hydration: 'visible',
    adapt: (p) => ({ slug: slugFromApiBase(p.apiBase) }),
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
