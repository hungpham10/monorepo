import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { BundleCache, normalizeHost, parseBundle } from '../bundle';

const RUST_FIXTURE = path.resolve(
  process.cwd(),
  '../backend/crates/models/bundle/tests/fixtures/bundle.json',
);

describe('bundle.normalizeHost (mirror Rust)', () => {
  it('lowercases, strips port and trailing dot', () => {
    expect(normalizeHost('Petverse.VN:443.')).toBe('petverse.vn');
    expect(normalizeHost('petverse.vn')).toBe('petverse.vn');
    expect(normalizeHost('LOCALHOST:4321')).toBe('localhost');
    expect(normalizeHost('example.com.')).toBe('example.com');
  });
});

describe('bundle.parseBundle', () => {
  it('rejects invalid JSON and bad versions', () => {
    expect(() => parseBundle('not json')).toThrow(/JSON không hợp lệ/);
    expect(() => parseBundle('{"version":0,"hosts":{},"tenants":{}}')).toThrow(/version/);
    expect(() => parseBundle('{"version":1}')).toThrow(/hosts/);
    expect(() => parseBundle('{"version":1,"hosts":{}}')).toThrow(/tenants/);
  });

  it('parses the Rust fixture', () => {
    const text = fs.readFileSync(RUST_FIXTURE, 'utf-8');
    const bundle = parseBundle(text);
    expect(bundle.version).toBe(3);
    expect(bundle.tenants.petverse.brand).toBe('Lazy Cat Petverse');
  });
});

describe('bundle.BundleCache (TTL reload + fail safe)', () => {
  let tmpDir = '';
  let file = '';

  beforeEach(() => {
    tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'bundle-cache-'));
    file = path.join(tmpDir, 'bundle.json');
    fs.copyFileSync(RUST_FIXTURE, file);
  });

  afterEach(() => {
    fs.rmSync(tmpDir, { recursive: true, force: true });
    vi.restoreAllMocks();
  });

  function rewrite(mutator: (data: any) => void) {
    const data = JSON.parse(fs.readFileSync(file, 'utf-8'));
    mutator(data);
    fs.writeFileSync(file, JSON.stringify(data) + '\n');
  }

  it('reloads when version bumps after TTL', async () => {
    const cache = new BundleCache(file, 0); // ttl 0 → stat mỗi lần get() (sau ≥1ms)
    expect(cache.get()?.version).toBe(3);

    rewrite((d) => {
      d.version = 4;
      d.tenants.petverse.brand = 'Reloaded Brand';
    });
    // Ép mtime khác hẳn để không phụ thuộc độ phân giải timestamp của FS.
    const future = new Date(Date.now() + 5000);
    fs.utimesSync(file, future, future);
    await new Promise((r) => setTimeout(r, 5));

    expect(cache.get()?.version).toBe(4);
    expect(cache.get()?.tenants.petverse.brand).toBe('Reloaded Brand');
  });

  it('keeps old bundle when reload file is corrupt', () => {
    const cache = new BundleCache(file, 0);
    expect(cache.get()?.version).toBe(3);
    const errSpy = vi.spyOn(console, 'error').mockImplementation(() => {});

    fs.writeFileSync(file, '{ hỏng');
    // Ép mtime khác hẳn để không phụ thuộc độ phân giải timestamp của FS:
    // reload chỉ chạy khi mtime/size đổi (xem `get()`).
    const future = new Date(Date.now() + 5000);
    fs.utimesSync(file, future, future);
    // TTL 0 → stat ngay trong `get()`, nhưng cần ≥1ms để `lastCheck` lùi.
    return new Promise<void>((resolve) => setTimeout(() => {
      expect(cache.get()?.version).toBe(3);
      expect(errSpy).toHaveBeenCalled();
      resolve();
    }, 5));
  });

  it('returns null (fail closed) when file is missing at first load', () => {
    const errSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
    const cache = new BundleCache(path.join(tmpDir, 'khong-ton-tai.json'), 0);
    expect(cache.get()).toBeNull();
    expect(errSpy).toHaveBeenCalled();
  });
});
