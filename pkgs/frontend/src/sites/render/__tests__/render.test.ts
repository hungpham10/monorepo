import { describe, it, expect } from 'vitest';
import fs from 'node:fs';
import path from 'node:path';
import { parseBundle } from '../../bundle';
import { validateUi } from '../validateUi';
import { registeredKeys, isRegistered } from '../registry';
import { resolveScreenWithSources, screenFromBundleStored } from '../mergeProps';
import { sourcesFromSnapshot } from '../resolveBundle';
import type { DemoSnapshot } from '../../../lib/demoSnapshot';

const bundlePath = path.resolve(process.cwd(), 'bundle.json');
const bundle = parseBundle(fs.readFileSync(bundlePath, 'utf-8'));
const tenant = bundle.tenants['petverse'];

describe('render registry coverage', () => {
  it('every component key in bundle.json is registered', () => {
    const keys = new Set<string>();
    const walk = (sections: any[] = []) => {
      for (const s of sections) {
        keys.add(s.component);
        for (const children of Object.values(s.slots ?? {})) walk(children as any[]);
      }
    };
    for (const screen of Object.values(tenant.ui?.screens ?? {})) walk(screen.sections ?? []);
    for (const k of keys) expect(isRegistered(k), `key ${k}`).toBe(true);
  });

  it('Rust and TS registries agree on the 12 keys', () => {
    expect([...registeredKeys()].sort()).toEqual(
      ['CompareBar', 'EmptyState', 'ExchangeRateTable', 'FeedbackForm', 'FilterChips', 'FilterPanel', 'Footer', 'GoldCandleChart', 'GoldStoreDirectory', 'Header', 'ProductGrid', 'SearchHero'].sort(),
    );
  });
});

describe('validateUi (dev twin of Rust validate_ui)', () => {
  it('demo bundle ui is valid', () => {
    expect(validateUi(tenant.ui)).toEqual([]);
  });

  it('reports unknown component, bad token and bad binding', () => {
    const ui = JSON.parse(JSON.stringify(tenant.ui));
    ui.screens.home.sections[0].component = 'Nope';
    ui.screens.home.sections[1].props.style.tokens = { '--lc-primary': 'red' };
    ui.screens.search.sections[1].bindings = { items: { source: 'filters' } };
    const errs = validateUi(ui);
    expect(errs.some((e) => e.message.includes('unknown component'))).toBe(true);
    expect(errs.some((e) => e.message.includes('is not allowed'))).toBe(true);
    expect(errs.some((e) => e.message.includes('not declared in screen.data'))).toBe(true);
  });
});

describe('bundle resolver (no backend)', () => {
  const snapJson = JSON.parse(
    fs.readFileSync(path.resolve(process.cwd(), 'demo/snapshot.json'), 'utf-8'),
  ) as DemoSnapshot;

  it('resolves home sections with qualified ids and merged tokens', () => {
    const screen = screenFromBundleStored(bundle, 'petverse', 'home');
    expect(screen?.id).toBe('home');
    expect(screen?.sections.map((s) => s.component)).toEqual([
      'SearchHero',
      'FeedbackForm',
    ]);
    expect(screen?.sections[0].props.content.showChips).toBe(true);
    expect(screen?.sections.some((s) => s.component === 'FilterChips')).toBe(false);
    expect(screen?.sections[0].id).toBe('home/search');
    expect(screen?.sections[0].screenId).toBe('home');
    expect(screen?.sections[0].props.style.tokens['--lc-primary']).toBe('#F97316');
  });

  it('applies search params to the products binding', () => {
    const sources = sourcesFromSnapshot(snapJson, { health_need: ['kidney'] });
    const screen = resolveScreenWithSources(bundle, 'petverse', 'search', sources);
    const grid = screen?.sections.find((s) => s.component === 'ProductGrid');
    const items = grid?.props.content.items as any[] | undefined;
    expect(Array.isArray(items)).toBe(true);
    expect(items!.length).toBeGreaterThan(0);
    expect(items!.every((p) => (p.health_needs ?? []).includes('kidney'))).toBe(true);
  });

  it('unknown screen resolves to null', () => {
    expect(screenFromBundleStored(bundle, 'petverse', 'nope')).toBeNull();
  });
});
