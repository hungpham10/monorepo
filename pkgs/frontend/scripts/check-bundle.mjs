#!/usr/bin/env node
//! `npm run bundle:check [file]` — validate a bundle without Rust/backend.
//! Standalone on purpose (no TS import): keep rules in sync with
//! `src/sites/render/validateUi.ts` and Rust `bundle::validate_ui`.
//! Usage: node scripts/check-bundle.mjs [path/to/bundle.json]

import fs from 'node:fs';
import path from 'node:path';

const file = process.argv[2] ?? 'bundle.json';
const REGISTERED = [
  'SearchHero', 'FilterChips', 'FeedbackForm', 'Header', 'Footer',
  'ProductGrid', 'FilterPanel', 'CompareBar', 'EmptyState',
];
const CONTENT_FIELDS = {
  SearchHero: ['placeholder', 'submit_to', 'suggestions', 'show_filter'],
  FilterChips: ['items', 'selected'],
  FeedbackForm: ['heading', 'subtitle', 'placeholder', 'cta'],
  Header: [], Footer: [],
  ProductGrid: ['items', 'total'],
  FilterPanel: [], CompareBar: [],
  EmptyState: ['title', 'message'],
};
const TOKEN_KEY = /^--(lc|pc)-[a-z0-9-]+$/;
const TOKEN_VALUE =
  /^(#[0-9a-fA-F]{3}|#[0-9a-fA-F]{6}|#[0-9a-fA-F]{8}|[0-9]+(\.[0-9]+)?(px|rem|em|%)|var\(--[a-z0-9-]+\))$/;

const errors = [];
const err = (field, message) => errors.push(`${field}: ${message}`);

let text;
try {
  text = fs.readFileSync(file, 'utf-8');
} catch (e) {
  console.error(`bundle:check: cannot read ${file} (${e.message})`);
  process.exit(1);
}

let bundle;
try {
  bundle = JSON.parse(text);
} catch (e) {
  console.error(`bundle:check: ${file}: JSON invalid (${e.message})`);
  process.exit(1);
}

if (!bundle || typeof bundle.version !== 'number' || bundle.version <= 0) err('version', 'must be a number > 0');
if (!bundle.hosts || typeof bundle.hosts !== 'object') err('hosts', 'missing');
if (!bundle.tenants || typeof bundle.tenants !== 'object') err('tenants', 'missing');

function checkTokens(tokens, where) {
  for (const [k, v] of Object.entries(tokens ?? {})) {
    if (!TOKEN_KEY.test(k)) err('ui.tokens', `${where} token key "${k}" must match ^--(lc|pc)-[a-z0-9-]+$`);
    if (!TOKEN_VALUE.test(v)) err('ui.tokens', `${where} token "${k}" value "${v}" is not allowed`);
  }
}

function validateSection(screen, section, depth, seen) {
  const where = `screen "${screen.id}" section "${section.id}"`;
  if (depth > 2) { err('ui.sections', `${where} exceeds nesting depth 2`); return; }
  if (seen.has(section.id)) err('ui.sections', `${where} duplicate section id`);
  seen.add(section.id);
  if (!REGISTERED.includes(section.component)) {
    err('ui.sections', `${where} unknown component "${section.component}" (registered: ${REGISTERED.join(', ')})`);
    return;
  }
  checkTokens(section.props?.style?.tokens, where);
  const declared = new Set(screen.data ?? []);
  const allowed = CONTENT_FIELDS[section.component] ?? [];
  for (const [key, binding] of Object.entries(section.bindings ?? {})) {
    if (!allowed.includes(key)) err('ui.bindings', `${where} binding key "${key}" is not a content field of ${section.component}`);
    if (!declared.has(binding.source)) err('ui.bindings', `${where} binding "${key}" source "${binding.source}" not declared in screen.data`);
  }
  for (const children of Object.values(section.slots ?? {})) {
    for (const child of children) validateSection(screen, child, depth + 1, seen);
  }
}

for (const [slug, tenant] of Object.entries(bundle.tenants ?? {})) {
  const ui = tenant?.ui;
  if (!ui) continue;
  const screens = ui.screens ?? {};
  if (Object.keys(screens).length === 0) err('ui', `tenant "${slug}": screens must be non-empty when ui is present`);
  for (const [key, screen] of Object.entries(screens)) {
    if (key !== screen.id) err('ui', `tenant "${slug}": screens key "${key}" must equal screen.id "${screen.id}"`);
    if (!screen.route?.startsWith('/')) err('ui', `tenant "${slug}": screen "${screen.id}" route "${screen.route}" must start with '/'`);
    checkTokens(screen.tokens, `tenant "${slug}" screen "${screen.id}"`);
    const seen = new Set();
    for (const section of screen.sections ?? []) validateSection(screen, section, 1, seen);
  }
}

if (errors.length > 0) {
  console.error(`bundle:check: ${file}: ${errors.length} error(s)`);
  for (const e of errors) console.error(`  ${e}`);
  process.exit(1);
}
console.log(`bundle:check: ${file}: OK (version ${bundle.version}, ${Object.keys(bundle.tenants ?? {}).length} tenant(s))`);
