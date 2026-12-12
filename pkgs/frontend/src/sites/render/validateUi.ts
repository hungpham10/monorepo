//! Hand-written UI validation (dev twin of Rust `validate_ui`, docs/10 §2/§6).
//! Same rules, same error style (collect all, field + message). No new deps.

import type { UiDoc, UiSection, UiScreen } from '../bundle';
import { isRegistered, registeredKeys } from './registry';

export interface UiError {
  field: string;
  message: string;
}

/** Valid `content` keys per component (mirror of the Rust registry). */
export const CONTENT_FIELDS: Record<string, string[]> = {
  SearchHero: ['placeholder', 'submit_to', 'suggestions', 'show_filter'],
  FilterChips: ['items', 'selected'],
  FeedbackForm: ['heading', 'subtitle', 'placeholder', 'cta'],
  Header: [],
  Footer: [],
  ProductGrid: ['items', 'total'],
  FilterPanel: [],
  CompareBar: [],
  EmptyState: ['title', 'message'],
};

/** Allowed style variants per component (mirror of the Rust registry). */
export const VARIANTS: Record<string, string[]> = {
  SearchHero: ['default', 'compact'],
  FilterChips: ['default', 'compact'],
  FeedbackForm: ['default'],
  Header: ['default'],
  Footer: ['default'],
  ProductGrid: ['default', 'compact'],
  FilterPanel: ['default'],
  CompareBar: ['default'],
  EmptyState: ['default'],
};

const TOKEN_KEY = /^--(lc|pc)-[a-z0-9-]+$/;
const TOKEN_VALUE =
  /^(#[0-9a-fA-F]{3}|#[0-9a-fA-F]{6}|#[0-9a-fA-F]{8}|[0-9]+(\.[0-9]+)?(px|rem|em|%)|var\(--[a-z0-9-]+\))$/;

function checkTokens(
  tokens: Record<string, string>,
  where: string,
  errors: UiError[],
): void {
  for (const [k, v] of Object.entries(tokens)) {
    if (!TOKEN_KEY.test(k)) {
      errors.push({ field: 'ui.tokens', message: `${where} token key "${k}" must match ^--(lc|pc)-[a-z0-9-]+$` });
    }
    if (!TOKEN_VALUE.test(v)) {
      errors.push({ field: 'ui.tokens', message: `${where} token "${k}" value "${v}" is not allowed` });
    }
  }
}

function validateSection(
  screen: UiScreen,
  section: UiSection,
  depth: number,
  seen: Set<string>,
  errors: UiError[],
): void {
  const where = `screen "${screen.id}" section "${section.id}"`;
  if (depth > 2) {
    errors.push({ field: 'ui.sections', message: `${where} exceeds nesting depth 2` });
    return;
  }
  if (seen.has(section.id)) {
    errors.push({ field: 'ui.sections', message: `${where} duplicate section id` });
  }
  seen.add(section.id);

  if (!isRegistered(section.component)) {
    errors.push({
      field: 'ui.sections',
      message: `${where} unknown component "${section.component}" (registered: ${registeredKeys().join(', ')})`,
    });
    return;
  }

  const variant = section.props?.style?.variant;
  if (variant && !(VARIANTS[section.component] ?? []).includes(variant)) {
    errors.push({
      field: 'ui.sections',
      message: `${where} variant "${variant}" not allowed for ${section.component}`,
    });
  }
  checkTokens(section.props?.style?.tokens ?? {}, where, errors);

  const declared = new Set(screen.data ?? []);
  const allowedFields = CONTENT_FIELDS[section.component] ?? [];
  for (const [key, binding] of Object.entries(section.bindings ?? {})) {
    if (!allowedFields.includes(key)) {
      errors.push({
        field: 'ui.bindings',
        message: `${where} binding key "${key}" is not a content field of ${section.component}`,
      });
    }
    if (!declared.has(binding.source)) {
      errors.push({
        field: 'ui.bindings',
        message: `${where} binding "${key}" source "${binding.source}" not declared in screen.data`,
      });
    }
  }

  for (const children of Object.values(section.slots ?? {})) {
    for (const child of children) validateSection(screen, child, depth + 1, seen, errors);
  }
}

/** Validate a `Tenant.ui` document. Returns collected errors (empty = valid). */
export function validateUi(ui: UiDoc | undefined | null): UiError[] {
  const errors: UiError[] = [];
  if (!ui) return errors;
  const screens = ui.screens ?? {};
  if (Object.keys(screens).length === 0) {
    errors.push({ field: 'ui', message: 'ui: screens must be non-empty when ui is present' });
    return errors;
  }
  for (const [key, screen] of Object.entries(screens)) {
    if (key !== screen.id) {
      errors.push({ field: 'ui', message: `ui: screens key "${key}" must equal screen.id "${screen.id}"` });
    }
    if (!screen.route?.startsWith('/')) {
      errors.push({ field: 'ui', message: `ui: screen "${screen.id}" route "${screen.route}" must start with '/'` });
    }
    checkTokens(screen.tokens ?? {}, `screen "${screen.id}"`, errors);
    const seen = new Set<string>();
    for (const section of screen.sections ?? []) {
      validateSection(screen, section, 1, seen, errors);
    }
  }
  return errors;
}
