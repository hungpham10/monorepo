# Search architecture — Index, Ranking & Storage

Scope: the Dot-3 keyword search — substring/prefix matching, BM25 ranking,
structured + range filtering, and **durable storage in Postgres** — so the
`search` → `data` → `api` contracts do not move after coding starts.

Related: `docs/08-data-pipeline.md` (Sheet → Snapshot → warm start),
`docs/05-database.md §3.12–3.14` (storage tables), `docs/architecture.md §4.1` (REST contract).

```mermaid
flowchart TD
    subgraph ORIGIN["1. Origin"]
        SHEET["Google Sheet<br/>(editor owns content)"]
    end
    subgraph STORE["2. Store — Postgres (durable, versioned)"]
        VER["sys_catalog_version<br/>active pointer"]
        DOC["sys_catalog_doc<br/>document + price_value"]
        TERM["sys_search_term<br/>term · df · postings (JSONB)"]
    end
    subgraph QUERY["3. Query — RAM, per tenant"]
        IDX["search::Index<br/>postings · trie · facets · range<br/>Arc Snapshot, immutable"]
    end
    SNAP["snapshot.json<br/>(fallback only)"]

    SHEET -->|"refresh 15m / webhook HMAC"| VER
    VER --> DOC
    VER --> TERM
    DOC -->|"boot: load active version"| IDX
    TERM -->|"boot: build Index"| IDX
    SNAP -.->|"DB down / missing"| IDX
    API["REST /v1/search"] -->|"read Arc only"| IDX
```

**Principle:** the DB is **never on the request path**. Requests touch only
`Arc<Snapshot>` in RAM. The DB is the durable *store* and a boot *accelerator*,
not the query engine.

## 1. Scope

### In scope

| # | Capability | Mechanism |
|---|---|---|
| S1 | Keyword search over `name`, `brand`, `health_needs`, `description` | Inverted index + BM25 |
| S2 | Prefix matching while typing (`roya` → `royal`) | Radix trie over the vocabulary |
| S3 | Arbitrary substring (`anin` → `canin`) | Trigram index (**optional**, D2) |
| S4 | Structured filters (`type`, `life_stage`, `health_need`, `species`, `brand`) | Bitsets over `doc_idx` |
| S5 | Range filter (`price`) | Sorted array + binary search (RAM) / B-tree (DB) |
| S6 | Durable storage, fast warm start, rollback | `sys_catalog_*`, `sys_search_term` |
| S7 | Stable ranking (same query → same order), gap-free pagination | Top-k heap + `product_id` tie-break |

### Out of scope (Dot-3)

- Autocomplete endpoint `/v1/suggest` (D3) — the trie is internal only.
- Phrase/slop scoring with positions (D4) — only if the golden test demands it.
- Vector/semantic search (`reco`, `opsense-mlib`) — Dot-6.
- Search-query logging/analytics, admin synonym UI.
- Cursor pagination (keeps `limit/offset`, see `docs/architecture.md §4.2`).

### Inherited constraints (do not break)

- `docs/05 §1`: **public requests never query the DB**. The DB is read only at
  boot/refresh. (The "DB is admin-only" rule stays true for the request path;
  the catalog store is additionally read at boot — see §9.)
- `docs/08 §4.3`: `data_version` changes only when content changes → stable `ETag`.
- `docs/08 §4.4`: warm start must work **with the DB down** (via `snapshot.json`).
- Crate layering `models → libraries → features → api`; `search` is a **pure
  library**: no DB, no `async`, no tenant knowledge, inputs are `Document`s.

## 2. Four algorithms — role and limits

| Algorithm | Real role | Not used for | Complexity |
|---|---|---|---|
| **BM25** | Scores relevance over the candidate set | Finding candidates (needs an index) | build O(N·L), query O(Σ df) |
| **Radix trie** | Token dictionary → postings; prefix expand | Ranking | lookup O(m), expand O(k) |
| **Trigram** | Candidate generation for arbitrary substrings | Ranking, prefix | O(m) + intersect O(Σ postings) |
| **KMP** | (not on the query path) | — | O(n+m) on **one** string |
| **Segment tree** | (not used) | — | O(log n) range update/query |

### 2.1 Why not KMP on the query path

KMP is substring search over **one** string, O(n+m). Scanning N products costs
O(N·L) (≈ 5,000 × ~600 chars ≈ 3M comparisons per query) and produces **no
relevance score**. The trigram index returns the same `contains` result at
~O(Σ postings of the rarest gram) and reuses postings for BM25. KMP stays in
this document as the **semantic definition** of S3 ("substring"), not the
implementation.

> Academic note for reviewers: trigram + intersect = "indexed substring
> search"; KMP = "linear scan". At this scale both return identical results,
> but the trigram scales and needs no separate pass.

### 2.2 Why not a segment tree

A segment tree is for **range aggregates with updates** (sum/min/max/histogram
over a mutating array). A Snapshot is **immutable** — built once per version,
then discarded. Therefore:

- Range filter (price, protein) = **sorted array + binary search**:
  build O(n log n) once, query O(log n + k).
- Facet counts per price bucket = **prefix sums** over the sorted array (O(1)
  after O(n)).
- In the DB, range uses a **B-tree index**
  (`sys_catalog_doc(version_id, price_value)`) — the same "sorted structure"
  idea without custom code.
- A segment tree becomes meaningful only if the data mutates continuously
  (Dot-4, DB as source of truth with realtime admin edits).

## 3. Why not Postgres Full-Text (`tsvector` + GIN)

| Criterion | Postgres FTS | This design |
|---|---|---|
| Real BM25 | No (`ts_rank_cd`, different formula) | Yes — k1/b/field boosts under our control |
| Prefix while typing | Weak (`to_tsquery('roya:*')`, tail only) | Radix trie, natural |
| Mid-word substring | No (needs `pg_trgm` + LIKE) | Trigram (optional) |
| Vietnamese | Needs `unaccent` + custom text-search config, extension-dependent | Hand-written folding table in code, deterministic |
| Request path | 1 DB query per request → breaks `docs/05 §1` | No DB touch |
| Reuse | SQL only | Same index for REST + GraphQL + later recommendation |

FTS is kept as a **fallback** if the RAM budget is exceeded (§9.3), not MVP.

## 4. Code layout

```text
crates/libraries/search/            # pure algorithms: no DB, no async, no tenant
  Cargo.toml
  src/lib.rs          # Index, Document, SearchRequest, SearchHit, build(), search()
  src/normalize.rs    # lowercase + Vietnamese accent folding (explicit table)
  src/tokenize.rs     # split, trim, stopwords, token length limits
  src/index.rs        # postings (CSR), df, dl, avgdl; filter bitsets
  src/bm25.rs         # pure scorer + hand-computed unit tests
  src/trie.rs         # radix trie over the vocabulary (term ranges)
  src/trigram.rs      # (D2) gram → doc bitset
  src/range.rs        # sorted vec + binary search (price, nutrition %)
  tests/golden.rs     # query → expected order (ranking regression)

crates/features/data/
  src/snapshot.rs     # Snapshot + `search: search::Index` field
  src/store.rs        # trait CatalogStore: load_active / publish / gc
  src/store_pg.rs     # sea-orm/sqlx impl for Postgres
  src/warm_start.rs   # DB → snapshot.json → Sheet chain
  src/refresh.rs      # refresh + write-through (§8.2)

crates/cmds/src/api/              # controllers call runtime.snapshot() only
```

Rules:

- `search` knows no tenant, no DB, no `async`. Input `&[Document]`, output
  `Vec<SearchHit>` + `total` → testable with a small fixture, no Postgres.
- `data` owns all I/O (Sheet, file, DB). `api` never sees `CatalogStore`.
- `Document` is a `search` type (not `catalog::Product`); `data` maps to it —
  `search` does not depend on `models`.

```rust
// search::Document — enough for indexing, no presentation fields
pub struct Document {
    pub key: String,            // product_id, stable across versions
    pub name: String,
    pub brand: String,
    pub health_needs: Vec<String>,
    pub description: String,
    pub product_type: String,   // filter bitset
    pub life_stage: String,
    pub species: Option<String>,
    pub price_value: Option<f64>,
}
```

## 5. Normalization & tokenization

Mandatory order (shared by build and query):

```mermaid
flowchart LR
    RAW["raw text"] --> NFC["Unicode NFC"] --> LC["lowercase<br/>(Unicode-aware)"]
    LC --> FOLD["fold Vietnamese accents<br/>àáảãạ… → a · đ → d"]
    FOLD --> SEP["'_' '-' '/' → space"]
    SEP --> SPLIT["split on whitespace + punctuation"]
    SPLIT --> STOP["drop stopwords<br/>và của cho với là the and for…"]
    STOP --> LEN["drop tokens &lt; 2 chars<br/>(keep numbers)"]
    LEN --> CUT["truncate tokens &gt; 32 chars"]
    CUT --> TOK["tokens"]
```

Decisions:

- **`đ` → `d`** (not kept) so query `do` matches `đồ`.
- Hand-written folding table in `normalize.rs` (no `deunicode` crate: output
  is not stable across versions, and only Vietnamese is needed).
- The normalized string is stored in `sys_catalog_doc.search_text` so a
  rebuild never re-normalizes (same `index_format` ⇒ same result).
- Query normalization uses the **same function** as documents; the golden
  test catches divergence.
- `index_format` (SMALLINT) bumps when any step above changes, or when the
  BM25 formula changes.

## 6. In-RAM index structure

```mermaid
graph TD
    subgraph IDX["search::Index (immutable, per version)"]
        direction LR
        VOC["Vocabulary<br/>terms · term_id · df"]
        TRIE["Radix trie<br/>(term ranges)"]
        CSR["Postings (CSR)<br/>offsets · docs · fields · tf"]
        STATS["Stats<br/>doc_len · avg_dl"]
        FACETS["Filter bitsets<br/>type · stage · need<br/>species · brand"]
        RANGE["Sorted range<br/>(price, nutrition %)"]
        DOCS["docs[] + by_key<br/>doc_idx → Document"]
    end
    VOC --> TRIE
    VOC --> CSR
    CSR --> STATS
    DOCS -.-> CSR
    FACETS -.-> DOCS
    RANGE -.-> DOCS
```

```rust
pub struct Index {
    // vocabulary
    terms: Vec<String>,                  // sorted; radix trie built from it
    term_id: HashMap<String, u32>,
    trie: Trie,                          // node → term range [lo, hi)

    // postings (CSR layout)
    post_offsets: Vec<u32>,              // [term_id] → offset
    post_docs: Vec<u32>,                 // doc_idx
    post_fields: Vec<u8>,                // bitmask name|brand|health|description
    post_tf: Vec<u16>,

    // stats
    doc_len: Vec<u32>,
    avg_dl: f32,
    df: Vec<u32>,

    // structured facets
    by_type: HashMap<String, BitSet>,
    by_stage: HashMap<String, BitSet>,
    by_need: HashMap<String, BitSet>,
    by_species: HashMap<String, BitSet>,
    by_brand: HashMap<String, BitSet>,

    // range
    price_sorted: Vec<(f64, u32)>,       // binary search
    price_min: f64,
    price_max: f64,

    docs: Vec<Document>,                 // doc_idx → Document
    by_key: HashMap<String, u32>,
}
```

Design notes:

- **CSR** (compressed sparse row) instead of `Vec<Vec<Posting>>`: one
  allocation for postings, cache-friendly, read-only after build.
- Filter bitsets: < 1 KB per field at 5,000 docs → word-wise `AND` intersect.
- `doc_idx` is **sorted-by-`product_id` order** within a version →
  deterministic across builds, and DB postings can reference it.
- The trie stores **term ranges**, not postings → prefix expand returns a
  range, then walks CSR without copying.

### 6.1 Complexity

| Operation | Cost |
|---|---|
| Build index | O(N·L) tokenize + O(T log T) vocabulary sort |
| Exact token | O(m) hash + O(df) posting scan |
| Prefix expand (m chars) | O(m + k), k = matching terms |
| Trigram intersect (D2) | O(Σ df(gram)) + O(N/64) bitset AND |
| BM25 score | O(Σ df of matching tokens) |
| Top-k | O(candidates · log k) heap |
| Range filter | O(log n + k) |
| Persist / load | O(N + T·avg_posting) I/O |

## 7. Storage in Postgres

### 7.1 Decision D1 — REVERSED: B-lite (DB is the source of truth)

> **Change note (2026-12-13):** D1 originally chose **A** (Sheet stays the
> content source; DB holds a derived index + docs only). That decision is
> **reversed to B-lite**: the DB is now the single source of truth and the
> Google Sheet is only a staging view. Rationale: a single writer + one
> publish path removes the "Sheet vs DB vs file, which is newer?" ambiguity
> at boot and on every refresh, and rollback becomes a flag flip. B-lite is
> deliberately narrower than full B — ingest writer + versioned publish
> only, **no admin CRUD, no audit log, no migration framework yet** (those
> stay Dot-4+ scope). Details: `docs/08 §3.8` (ingest contract),
> `plans/dot-3c-api-versioning-db-ingest.md`.

| | **A. Derived index + docs** (superseded) | **B-lite. DB as source of truth** (chosen) |
|---|---|---|
| Sheet | Still the content source | Staging view only; producer script pushes values grids via the ingest API |
| DB holds | Document + derived index, versioned | Staging batches, then the published version (docs + meta payloads); search terms land with M1.5b |
| `snapshot.json` | Fallback when DB is down (keeps old guarantee) | Boot fallback when DB is unset/down; warm-start order is now DB active → file → NotReady (`docs/08 §4.4`) |
| Rollback | Drop the active version | Flip `active` to the previous version (same mechanism, now authoritative) |
| Scope | +3 tables, +1 store, no API change | +2 staging tables + 1 meta table, +1 store trait, chunked ingest API; no admin CRUD/audit/migration framework |
| Risk | Index drift if build is buggy (mitigated by invariant checks + fallback) | Publish must be transactional (per-tenant advisory lock + single-TX flip); covered by PG integration tests |

**B-lite is chosen.** Full B (admin CRUD, audit, migrations) is revisited
when admins edit products directly (Dot-4+).

### 7.2 Schema

```mermaid
erDiagram
    sys_catalog_version ||--o{ sys_catalog_doc : "version_id"
    sys_catalog_version ||--o{ sys_search_term : "version_id"
    sys_catalog_version ||--o{ sys_catalog_meta : "version_id"
    sys_catalog_batch ||--o{ sys_catalog_batch_row : "batch_id"
    sys_tenant ||--o{ sys_catalog_version : "tenant_id"
    sys_tenant ||--o{ sys_catalog_batch : "tenant_id"
    sys_catalog_version {
        bigint id PK
        bigint tenant_id FK
        varchar data_version UK
        timestamptz generated_at
        int doc_count
        real avg_doc_len
        smallint index_format
        smallint active "1 = active, NULL = old"
    }
    sys_catalog_doc {
        bigint version_id PK, FK
        int doc_idx PK
        varchar product_id UK
        numeric price_value
        jsonb payload
        text search_text
    }
    sys_search_term {
        bigint version_id PK, FK
        varchar term PK
        int df
        jsonb postings "[[doc_idx, field_mask, tf], …]"
    }
    sys_catalog_meta {
        bigint version_id PK, FK
        varchar kind PK "filters|navigation|site"
        jsonb payload
    }
    sys_catalog_batch {
        bigint id PK
        bigint tenant_id FK
        varchar batch_token UK
        varchar status "staging|validated|published|aborted"
        varchar source_label
        timestamptz expires_at
    }
    sys_catalog_batch_row {
        bigint batch_id PK, FK
        varchar tab PK
        int chunk_idx PK
        int row_idx PK
        jsonb cells "values grid row, header order"
    }
```

DDL (canonical copy in `docs/05-database.md §3.12–3.14` + `§3.16–3.18`; files in
`sql/postgres/06-create-search-storage.sql` and `sql/mysql/06-create-search-storage.sql`).
`sys_catalog_meta` (filters/navigation/site payloads per version) and the
`sys_catalog_batch(_row)` staging pair landed with the D1 reversal (§7.1);
publish writes version + docs + meta, flips `active`, and drops staging in
one transaction under `pg_advisory_xact_lock(tenant_id)`:

```sql
-- sys_catalog_version: one row per publish; at most one active per tenant
CREATE TABLE IF NOT EXISTS sys_catalog_version (
    id            BIGINT GENERATED BY DEFAULT AS IDENTITY PRIMARY KEY,
    tenant_id     BIGINT NOT NULL,
    data_version  VARCHAR(64) NOT NULL,          -- SHA-256 hex content hash (docs/08 §4.3)
    generated_at  TIMESTAMPTZ NOT NULL,
    doc_count     INT NOT NULL,
    avg_doc_len   REAL NOT NULL,
    index_format  SMALLINT NOT NULL,
    active        SMALLINT DEFAULT NULL,         -- 1 = active; NULL = superseded
    created_at    TIMESTAMPTZ DEFAULT CURRENT_TIMESTAMP,
    CONSTRAINT uk_cat_ver_tenant_data   UNIQUE (tenant_id, data_version),
    CONSTRAINT uk_cat_ver_tenant_active UNIQUE (tenant_id, active),
    CONSTRAINT ck_cat_ver_active CHECK (active IS NULL OR active = 1)
);

-- sys_catalog_doc: source documents, enough to rebuild without the Sheet
CREATE TABLE IF NOT EXISTS sys_catalog_doc (
    version_id  BIGINT NOT NULL REFERENCES sys_catalog_version(id) ON DELETE CASCADE,
    doc_idx     INT NOT NULL,
    product_id  VARCHAR(64) NOT NULL,
    price_value NUMERIC(12,2) DEFAULT NULL,
    payload     JSONB NOT NULL,                  -- catalog::Product
    search_text TEXT NOT NULL,                   -- already normalized
    PRIMARY KEY (version_id, doc_idx),
    CONSTRAINT uk_cat_doc_product UNIQUE (version_id, product_id)
);

-- sys_search_term: vocabulary + df + postings
CREATE TABLE IF NOT EXISTS sys_search_term (
    version_id BIGINT NOT NULL REFERENCES sys_catalog_version(id) ON DELETE CASCADE,
    term       VARCHAR(64) NOT NULL,
    df         INT NOT NULL,
    postings   JSONB NOT NULL,                   -- [[doc_idx, field_mask, tf], ...]
    PRIMARY KEY (version_id, term)
);

CREATE INDEX IF NOT EXISTS idx_cat_doc_price     ON sys_catalog_doc(version_id, price_value);
CREATE INDEX IF NOT EXISTS idx_cat_doc_product   ON sys_catalog_doc(product_id);
CREATE INDEX IF NOT EXISTS idx_cat_ver_tenant    ON sys_catalog_version(tenant_id, active);
```

Notes:

- **Unique trick**: `UNIQUE (tenant_id, active)` with `active ∈ {1, NULL}` allows
  many superseded versions but exactly **one** active per tenant — on both
  Postgres and MySQL (partial indexes do not exist in MySQL).
- No `tenant_id` in `sys_search_term`: a version already belongs to one tenant
  (saves 8 bytes × tens of thousands of rows). Queries go through `version_id`.
- `postings` JSONB instead of a posting table: one term = a few dozen docs →
  1 row/term (~30–50k rows instead of ~500k), written once per version, read
  sequentially at boot. Inspectable via `jsonb_array_elements(postings)`.
- `payload` keeps the whole `catalog::Product` → REST/GraphQL can answer
  without the Sheet; `search_text` is the derived rebuild input.

### 7.3 Size estimates

| Corpus | doc rows | term rows | DB size | RAM index | Boot load |
|---|---|---|---|---|---|
| 500 products | 500 | ~6k | ~1 MB | ~1 MB | < 30 ms |
| 5,000 products | 5,000 | ~50k | ~12 MB | ~8–12 MB | 100–300 ms |
| 50,000 products (Dot-6) | 50,000 | ~500k | ~120 MB | ~100 MB | 1–3 s (consider lazy) |

### 7.4 Why not one blob

| | Normalized tables (chosen) | One `BYTEA` blob |
|---|---|---|
| Atomic publish | Transaction + `active` flip | 1 row, simplest |
| Inspect/debug | SQL | Must decode |
| SQL facet/range fallback | Yes | No |
| Write cost | ~12 MB | ~12 MB (~3 MB compressed) |
| Code | +~200 lines of store | Less |

A blob is the **downgrade path** if schedule slips: same API shape, only
`store.rs` changes. It is Plan B, not MVP.

## 8. Flows

### 8.1 Boot / warm start (3 steps, with fallback)

```mermaid
flowchart TD
    START["TenantRuntime::warm_start()"] --> DB{"1 · DB<br/>load_active(tenant)"}
    DB -->|"active version found<br/>+ index_format match<br/>+ invariants hold"| READYDB["Ready<br/>source = db"]
    DB -->|"miss: no row / format mismatch<br/>/ invariant fail / DB down"| FILE{"2 · snapshot.json<br/>(docs/08 §4.4)"}
    FILE -->|"parse OK + format match<br/>tokenize → build Index"| READYFILE["Ready<br/>source = file"]
    FILE -->|"corrupt / missing"| NOTREADY["NotReady<br/>503 + Retry-After: 5<br/>background refresh"]
    READYDB --> SERVE["serve"]
    READYFILE --> SERVE
```

```text
1. store.load_active(tenant_id)
   ├─ SELECT … FROM sys_catalog_version WHERE tenant_id = ? AND active = 1
   ├─ index_format != CURRENT → miss (log, do NOT delete)
   ├─ load sys_catalog_doc  (ORDER BY doc_idx)   → Vec<Document>
   ├─ load sys_search_term  (ORDER BY term)      → postings, df
   ├─ invariant check (§8.4) fails → miss
   └─ Index::from_parts(...) → Ready {source: db}
2. snapshot.json (docs/08 §4.4)
   ├─ parse + format match → tokenize + build Index → Ready {source: file}
   └─ (at large corpus this is the expensive step — DB is faster)
3. both fail → NotReady + background refresh (503 + Retry-After: 5)
```

Required log: `warm start slug=… source=db|file version=… docs=… terms=… ms=…`.
Metrics: `search_boot_seconds{source}`, `search_boot_fallback_total{reason}`.

**Important:** step 1 reads the DB, but at **boot**, not on the request path.
A DB outage at boot never kills the process — it only falls back to the file.

### 8.2 Publish (write-through, one transaction)

```mermaid
sequenceDiagram
    participant R as refresh_once()
    participant DB as Postgres
    participant RAM as Arc Snapshot
    participant FS as snapshot.json
    R->>R: fetch Sheet → validate → build Snapshot + Index
    alt content hash unchanged
        R->>RAM: swap (no-op content), touch last_refresh
        Note over R,DB: no DB write, ETag unchanged
    else content changed
        R->>DB: BEGIN
        DB-->>R: INSERT sys_catalog_version (…, active = NULL) → id
        R->>DB: bulk INSERT sys_catalog_doc (doc_idx = product_id order)
        R->>DB: bulk INSERT sys_search_term (term, df, postings)
        R->>DB: UPDATE active = NULL where tenant AND active = 1
        R->>DB: UPDATE active = 1 where id = new
        R->>DB: DELETE superseded beyond newest 2 (cascade)
        DB-->>R: COMMIT
        R->>RAM: swap Arc Snapshot (readers see old or new)
        R->>FS: atomic write snapshot.json (retention 2)
        R->>R: write report.json { storage: "ok" }
    end
```

Version lifecycle:

```mermaid
stateDiagram-v2
    [*] --> Building: INSERT version (active = NULL)
    Building --> Active: commit + flip active = 1
    Building --> [*]: transaction fails (row rolled back)
    Active --> Superseded: new version committed
    Superseded --> [*]: GC (keep newest 2 per tenant)
```

- Order is **commit DB → swap RAM → write file**. If the swap somehow failed
  after commit, RAM stays old and the next boot uses the new DB version
  (acceptable). If the file write fails after commit, RAM + DB are correct and
  the next tick rewrites the file.
- **DB down at refresh:** still publish RAM + write `snapshot.json` (the
  catalog must live), write `report.json` with `storage: "degraded"`, retry
  next tick. Content is never rolled back. New report field:
  `"storage": "ok" | "degraded"`.
- `data_version` remains the single source for `ETag` / `X-Data-Version`;
  the DB only mirrors it.

### 8.3 Query pipeline

```mermaid
flowchart TD
    Q["GET /v1/search?q=…&type=…&limit=20&offset=0"] --> V{"0 · validate<br/>q 1–100 chars<br/>limit 1–50, offset ≥ 0"}
    V -->|"invalid"| E422["422 {error: …}"]
    V -->|"ok"| N["1 · normalize(q)<br/>tokens"]
    N --> REC["2 · RECALL<br/>for each token: trie exact ∪ prefix"]
    REC -->|"empty (and D2)"| TRI["trigram lookup"]
    REC --> AND["AND across tokens"]
    TRI --> AND
    AND --> FILT["∩ facet bitsets<br/>type · stage · need · species · brand"]
    FILT --> RANGE["∩ price range<br/>(binary search)"]
    RANGE --> EMPTY{"candidate empty?"}
    EMPTY -->|"yes"| OUT0["200 {items: [], total: 0}"]
    EMPTY -->|"no"| SCORE["3 · SCORE (candidates only)<br/>Σ BM25(token,doc) × field boost"]
    SCORE --> ORDER["4 · ORDER top-k heap<br/>tie-break: product_id asc"]
    ORDER --> PAGE["5 · PAGINATE skip offset, take limit"]
    PAGE --> OUT["6 · items (summary + nutrition + score)<br/>total = pre-pagination count"]
```

Semantics to lock:

- **AND across tokens** (each token must appear in ≥1 field). AND avoids noise
  at small catalog sizes; OR + min-should is a one-line change in step 2 (D7).
- **Prefix on every token ≥ 2 chars** (trie expansion is cheap; a submitted
  query is a complete query, unlike autocomplete).
- `score` appears only in `/v1/search`, not in `/v1/products` (browse).
- `total` = candidate count **after filters, before pagination**.

### 8.4 Invariants checked on DB load

Any failure → **miss** (no panic, no DB mutation):

1. `doc_count` equals the row count of `sys_catalog_doc`.
2. `doc_idx` is contiguous `0..doc_count` (no gaps, no duplicates).
3. `product_id` unique, matches `^[a-zA-Z0-9_-]{1,64}$`.
4. Per term: `df == postings.len()`; every `doc_idx < doc_count`.
5. `term` is normalized (`term == normalize(term)`), non-empty, ≤ 64 chars.
6. `avg_doc_len > 0` when `doc_count > 0`; `df ≤ doc_count`.
7. `index_format == CURRENT`.

Failure → log `warm start … reason=invariant:<n>` → step 2 (file) → step 3.

### 8.5 Deletion & GC

- GC by version: keep **2** per tenant (active + previous). Runs at the end of
  each successful refresh; deletes older versions (doc/term cascade).
- Tenant deletion: delete `sys_catalog_version` rows by `tenant_id` (runbook).
- No per-row UPDATE → no "half-old, half-new" index state.

## 9. API & contract

### 9.1 `/v1/search`

```http
GET /api/petverse/v1/search?q=hat+royal&type=dry&life_stage=adult&health_need=skin&species=cat&brand=Royal+Canin&price_min=50000&price_max=300000&limit=20&offset=0
```

| Param | Type | Required | Notes |
|---|---|---|---|
| `q` | string | ✔ | 1–100 chars after trim |
| `type` | enum | | `dry\|wet\|treat`; multiple allowed, **comma-separated only** (`type=dry,wet`) — OR between values (home chip `wet_treat` carries the explicit target query `type=wet,treat` in its bundle item data — FE does not infer it from the chip value). Repeated params (`type=dry&type=wet`) are not supported: `SearchInput`/`ProductsInput` fields are `Option<String>` split on commas (`split_param()`); duplicate occurrences fail deserialization |
| `life_stage` | enum | | `kitten\|adult\|senior\|all` |
| `health_need` | enum | | multiple allowed, **comma-separated only** (`health_need=skin,urinary`) |
| `species` | enum | | `cat\|dog\|all` (D5 — new Sheet column) |
| `brand` | string | | exact match after normalization (D6) |
| `price_min` / `price_max` | int (VND) | | range filter. Frontend buckets are UI labels only; each price option in the filter catalog carries numeric `min`/`max` from the backend, and FE maps the selected bucket to these ranges generically (no FE-side bucket table); the API never sees bucket names |
| `limit` / `offset` | int | | 1–50 / ≥ 0 |

Response `200`. List items are **summary + `nutrition`** — `description`,
`ingredients`, `highlights` and `warnings` are omitted (no list UI renders
them; `ProductCard` still needs `nutrition` for dry-matter values). Detail
fields appear only on the detail shape (`/v1/product`, GraphQL `product`,
`compare`). Adding them to lists later is additive; removing them later
would be breaking, so lists start without them:

```json
{
  "items": [
    {
      "id": "rc-adult-1",
      "name": "Royal Canin Adult",
      "brand": "Royal Canin",
      "image_url": "/images/rc-adult-1.webp",
      "price": "230.000đ",
      "product_type": "dry",
      "life_stage": "adult",
      "health_needs": ["skin"],
      "species": "cat",
      "score": 12.4831,
      "nutrition": { "protein": 32.0, "fat": 15.0, "fiber": 2.0, "moisture": 10.0,
                     "calcium": 1.2, "phosphorus": 0.9, "carb": 35.0 }
    }
  ],
  "total": 37,
  "limit": 20,
  "offset": 0
}
```

### 9.2 GraphQL

Mounted: `search(q: String!, filter: ProductFilterInput, limit: Int, offset: Int): ProductConnection`
— same `Index`, same scoring, different transport. SSR pages (`/search` first-page
results) consume it via GraphQL; CSR islands (`SearchBox`/`ProductGrid`) keep using
REST `/v1/search` + `/v1/products` directly (see `docs/architecture.md §4.2`).

### 9.3 Headers & cache

- `/v1/search` is a `GET` → `ETag: "<data_version>"`; matching
  `If-None-Match` → `304` (no body). Query string is part of the client/CDN
  key, but ETag by `data_version` stays correct: same version ⇒ same index ⇒
  same result.
- nginx: `proxy_no_cache 1; proxy_cache_bypass 1;` +
  `limit_req zone=search burst=10 nodelay` (`docs/04 §5`).
- No nginx response caching for search (large query space, low hit rate).
- If the RAM budget is exceeded (Dot-6), the FTS fallback (§3) becomes
  viable: same API, DB-side scoring. Not planned for Dot-3.

## 10. Degradation & failures

| Situation | Behaviour |
|---|---|
| DB down at boot, `snapshot.json` exists | Ready from file, log `source=file`; health 200 |
| DB down at boot, no file | `NotReady` 503, background refresh |
| DB down at refresh | Still publish RAM + file; `report.storage = "degraded"`; retry next tick |
| DB has unknown `index_format` | Skip version, use file (log warn), never delete |
| Active version violates invariants | Skip (as above); refresh creates a new version |
| DB commit OK, file write fails | RAM + DB correct; file stale; log; next tick rewrites |
| Two refreshes at once | `tokio::sync::Mutex` — next tick skips |
| Empty / over-long query | `422` `{ "error": "q: must be 1-100 chars" }` |
| No results | `200` + `items: []`, `total: 0` (never 404) |
| Unknown tenant | `404` from the dispatcher (existing) |

## 11. Test plan

### 11.1 Unit (`cargo test -p search`)

| Test | Expectation |
|---|---|
| `normalize` | `"Mèo ĐỒ Ăn"` → `"meo do an"`; idempotent |
| `tokenize` | stopwords dropped, numbers kept, long tokens cut, `-`/`/` split |
| `bm25` hand-computed | 3 docs, 2 terms, k1=1.2/b=0.75 → matches formula ±1e-6 |
| prefix | `roya` matches `royal`, `royalcanin` |
| AND tokens | `hat royal` returns only docs containing both |
| field boost | name match ranks above description match |
| tie-break | equal scores → `key` ascending |
| pagination | `limit=10 offset=10` has no dupes/gaps vs full list |
| range | `price_min/max` inclusive at boundaries |
| empty candidate | returns empty, no panic |

### 11.2 Golden ranking (`tests/golden.rs`)

Fixture of 20 real products (Vietnamese + English names, with/without accents,
brand inside the name). The `(query, filter) → [id…]` table is written **before**
implementing (spec-first). Changing the formula/boosts requires an intentional
golden diff in review.

### 11.3 Integration (`cargo test -p data`, Postgres or `sqlx::test`)

| Test | Expectation |
|---|---|
| publish → load | identical `data_version`, `doc_count`, `avg_dl`, result order |
| publish twice, same data | no new version row (content hash unchanged → idempotent) |
| publish changed data | new version active, old `active = NULL`, ≤ 2 versions kept |
| DB down on load | falls back to `snapshot.json`, `source=file` |
| DB down on publish | RAM + file updated, `report.storage = "degraded"` |
| corrupt postings | invariant fails → file fallback, no panic |
| unknown `index_format` | file fallback |

### 11.4 Load/bench (not an MVP gate, record the numbers)

Build index for 1k/5k docs; measure p50/p95 for 1/2/3-token queries and boot
from DB vs file. MVP acceptance: p95 query < 5 ms, boot < 500 ms @ 5k docs.

## 12. Implementation order

| Step | Content | Gate |
|---|---|---|
| 1 | `search` crate: normalize → tokenize → postings → BM25 → trie → range | unit + golden pass, no DB needed |
| 2 | `data::store` trait + Postgres impl; DDL Postgres/MySQL | `sqlx::test` publish/load |
| 3 | 3-step warm start + invariant checks | DB down → file; corrupt file → 503 |
| 4 | Refresh write-through + GC + `report.storage` | unchanged data → no DB write |
| 5 | REST `/v1/search` + `/v1/products` (new filters) | shape per `docs/architecture.md §4.1`, 422/304 |
| 6 | `scripts/smoke-dot3.sh` (boot twice, DB down, 304, 429) | ALL OK |

## 13. Decisions

| # | Question | Decision (default) | If changed |
|---|---|---|---|
| **D1** | DB: derived store (A) or source of truth (B)? | **B-lite** (reversed 2026-12-13, §7.1): DB truth + ingest writer; admin CRUD/audit/migrations still deferred | A: Sheet-polled derived store (superseded) |
| **D2** | Trigram (mid-word substring)? | **Yes if the golden test needs it** (~150 lines + gram table) | Prefix only; `anin` does not match `canin` |
| **D3** | `/v1/suggest` endpoint? | **No** in Dot-3 | + endpoint, FE debounce, own rate limit |
| **D4** | Phrase bonus (positions)? | **Not initially**; enable if golden demands | +positions in postings (DB ~2×) |
| **D5** | New Sheet column `species`? | **Yes** (`cat\|dog\|all`) — needed for `/category/meo\|cho` | Drop category from MVP |
| **D6** | `brand` filter server-side or FE? | **Server** (correct over the whole catalog) | FE filters only the current page |
| **D7** | AND between tokens? | **AND** | OR + min-should: one-line change in recall |
| **D8** | Postings JSONB or own table? | **JSONB** | Own table: +rows, easier to inspect, slower |
| **D9** | Postgres mandatory? | **Optional** — DB down still runs via file | Mandatory: loses "restart with DB down" |

## 14. Reviewer notes

- Easiest to get wrong: `normalize` differing between build and query → the
  golden test must include accented and un-accented forms of the same query.
- Easiest silent regression: forgetting to bump `index_format` after changing
  tokenization → boot loads an old index with new queries, results drift with
  no error. Bumping is mandatory on any §5 change.
- Easiest bloat: `payload` + `description` in list responses. Locked
  (2026-12-11): lists are summary + `nutrition`, no `description` (§9.1).
- Open (not Dot-3): a search-query log to improve the dictionary later
  (`sys_search_log`; privacy: no IPs, only query + timestamp + tenant).
