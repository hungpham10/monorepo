//! Pure props resolution (docs/10 §5): apply bindings into `content`, merge
//! style tokens (`theme < screen < section`), qualify section ids.
//! Shared by the bundle-only dev resolver and the live fallback (step 2,
//! props as stored). No I/O here.

import type { Bundle, UiDoc, UiSection, UiScreen } from '../bundle';
import { isRegistered } from './registry';
import type { ResolvedProps, ResolvedScreen, ResolvedSection } from './types';

export type SourceValues = Record<string, unknown>;

function lookupPath(source: unknown, path?: string): unknown {
  if (!path) return source;
  let cur: unknown = source;
  for (const part of path.split('.')) {
    if (cur && typeof cur === 'object' && part in (cur as Record<string, unknown>)) {
      cur = (cur as Record<string, unknown>)[part];
    } else {
      return undefined;
    }
  }
  return cur;
}

function mergeTokens(
  theme: Record<string, string>,
  screen: Record<string, string>,
  section: Record<string, string>,
): Record<string, string> {
  return { ...theme, ...screen, ...section };
}

function normalizeSection(
  section: UiSection,
  screenId: string,
  screenTokens: Record<string, string>,
  themeTokens: Record<string, string>,
  sources: SourceValues | null,
  depth: number,
): ResolvedSection | null {
  if (depth > 2) return null;
  if (!isRegistered(section.component)) {
    console.warn(`[render] unknown component "${section.component}" (section ${section.id}); dropped`);
    return null;
  }

  const content: Record<string, unknown> = { ...(section.props?.content ?? {}) };
  if (sources) {
    for (const [key, binding] of Object.entries(section.bindings ?? {})) {
      if (!(binding.source in sources)) return null;
      const value = lookupPath(sources[binding.source], binding.path);
      if (value === undefined) return null;
      content[key] = value;
    }
  }

  const styleIn = section.props?.style ?? {};
  const props: ResolvedProps = {
    content,
    style: {
      variant: styleIn.variant,
      width: styleIn.width,
      height: styleIn.height,
      radius: styleIn.radius,
      tokens: mergeTokens(themeTokens, screenTokens, styleIn.tokens ?? {}),
    },
    layout: { ...(section.props?.layout ?? {}) },
  };

  const slots: ResolvedSection['slots'] = [];
  for (const [name, children] of Object.entries(section.slots ?? {})) {
    const resolved: ResolvedSection[] = [];
    for (const child of children) {
      const r = normalizeSection(child, screenId, screenTokens, themeTokens, sources, depth + 1);
      if (r) resolved.push(r);
    }
    if (resolved.length > 0) slots.push({ name, sections: resolved });
  }

  return {
    id: `${screenId}/${section.id}`,
    screenId,
    component: section.component,
    hydration: section.hydration ?? 'none',
    props,
    slots,
  };
}

function toResolved(
  ui: UiDoc,
  screen: UiScreen,
  themeTokens: Record<string, string>,
  sources: SourceValues | null,
): ResolvedScreen {
  const sections: ResolvedSection[] = [];
  for (const s of screen.sections ?? []) {
    const r = normalizeSection(s, screen.id, screen.tokens ?? {}, themeTokens, sources, 1);
    if (r) sections.push(r);
  }
  return {
    id: screen.id,
    route: screen.route,
    title: screen.title ?? '',
    version: ui.version,
    tokens: { ...(screen.tokens ?? {}) },
    sections,
  };
}

function findScreen(bundle: Bundle, slug: string, id: string): { ui: UiDoc; screen: UiScreen; theme: Record<string, string> } | null {
  const tenant = bundle.tenants?.[slug];
  const ui = tenant?.ui;
  if (!ui) return null;
  const screen = ui.screens?.[id];
  if (!screen) return null;
  return { ui, screen, theme: tenant.theme?.tokens ?? {} };
}

/** Fallback step 2: props as stored in the bundle (no data binding). */
export function screenFromBundleStored(
  bundle: Bundle | null,
  slug: string,
  id: string,
): ResolvedScreen | null {
  if (!bundle) return null;
  const found = findScreen(bundle, slug, id);
  if (!found) return null;
  return toResolved(found.ui, found.screen, found.theme, null);
}

/** Resolve with named data sources applied (`products|filters|navigation|siteInfo`). */
export function resolveScreenWithSources(
  bundle: Bundle | null,
  slug: string,
  id: string,
  sources: SourceValues,
): ResolvedScreen | null {
  if (!bundle) return null;
  const found = findScreen(bundle, slug, id);
  if (!found) return null;
  return toResolved(found.ui, found.screen, found.theme, sources);
}
