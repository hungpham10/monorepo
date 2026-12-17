# Lazy Cat Petverse — Integration Test Plan (Browser UI)

## System Status
- **Container**: `lazycat-petverse-web-1` (healthy)
- **Image**: `ghcr.io/hungpham10/lazycat-monoserver:v0.1.2`
- **Port**: `http://localhost` (port 80)

---

## UI Test Cases

### 1. Homepage (`/`)
| Check | Expected | Pass/Fail | Notes |
|-------|----------|-----------|-------|
| Page loads | 200 OK, HTML rendered |  | |
| Hero section visible | Title, subtitle, CTA button |  | |
| Product grid | Shows product cards (from mock/data) |  | |
| Navigation bar | Logo, links (Home, Products, Login) |  | |
| Footer | Copyright, links |  | |
| No console errors | DevTools Console clean |  | |

### 2. Product Listing Page (`/products`)
| Check | Expected | Pass/Fail | Notes |
|-------|----------|-----------|-------|
| Page loads | 200 OK |  | |
| Product cards displayed | Image, name, price, brand |  | |
| Filters sidebar | Type, Life Stage, Health Need, Species, Brand, Price |  | |
| Filter interaction | Checkboxes update URL/product list |  | |
| Pagination / Load more | Works if >20 products |  | |
| Sort dropdown | Price asc/desc, name, etc. |  | |
| Empty state | Shows message if no products match |  | |

### 3. Product Detail Page (`/product/<id>`)
| Check | Expected | Pass/Fail | Notes |
|-------|----------|-----------|-------|
| Page loads | 200 OK |  | |
| Product image | Main image + thumbnails |  | |
| Product info | Name, price, brand, species, life stage |  | |
| Description | Full description rendered |  | |
| Nutrition facts | Table with protein, fat, fiber, etc. |  | |
| Ingredients list | Rendered |  | |
| Health needs | Badges/tags displayed |  | |
| Related products | Section at bottom |  | |
| Add to cart / CTA | Button present |  | |
| Breadcrumb | Home > Products > Product Name |  | |

### 4. Search Page (`/search?q=...`)
| Check | Expected | Pass/Fail | Notes |
|-------|----------|-----------|-------|
| Page loads | 200 OK |  | |
| Search query shown | "Results for: ..." |  | |
| Results grid | Matching products |  | |
| No results state | Friendly message if empty |  | |
| Search input | Pre-filled with query |  | |

### 5. Navigation & Layout
| Check | Expected | Pass/Fail | Notes |
|-------|----------|-----------|-------|
| Logo click → Home | Navigates to `/` |  | |
| Products link → `/products` | Navigates correctly |  | |
| Login link → `/login` | Redirects to IdP (Dex) |  | Known: 404 in v0.1.2 |
| Mobile menu | Hamburger opens/closes |  | Test mobile viewport |
| Responsive design | Works at 375px, 768px, 1440px |  | |
| Dark/light mode | Toggle works (if implemented) |  | |

### 6. Authentication UI
| Check | Expected | Pass/Fail | Notes |
|-------|----------|-----------|-------|
| `/login` page | Redirects to Dex (302) |  | ❌ Known: 404 in v0.1.2 |
| `/logout` | Redirects to Dex logout |  | ❌ Known: 404 in v0.1.2 |
| Protected page access | Redirects to login |  | Test `/staff/` if exists |
| User menu (after login) | Shows avatar, logout |  | Requires login |

### 7. Compare Page (`/compare?ids=a,b`)
| Check | Expected | Pass/Fail | Notes |
|-------|----------|-----------|-------|
| Page loads | 200 OK |  | |
| Comparison table | Side-by-side specs |  | |
| Highlight differences | Visual diff |  | |
| Remove product | X button works |  | |

### 8. Error States
| Check | Expected | Pass/Fail | Notes |
|-------|----------|-----------|-------|
| 404 page | Custom 404 for invalid routes |  | Try `/nonexistent` |
| 500 page | Friendly error (if triggered) |  | |
| Network error | Graceful degradation |  | |

### 9. Performance & Quality
| Check | Expected | Pass/Fail | Notes |
|-------|----------|-----------|-------|
| LCP (Largest Contentful Paint) | < 2.5s |  | DevTools Performance tab |
| CLS (Cumulative Layout Shift) | < 0.1 |  | |
| No hydration errors | Console clean (Svelte islands) |  | |
| Images load | No broken images |  | |
| Fonts load | No FOIT/FOUT |  | |

### 10. Accessibility (Basic)
| Check | Expected | Pass/Fail | Notes |
|-------|----------|-----------|-------|
| Semantic HTML | Header, main, footer, nav |  | |
| Alt text on images | All product images have alt |  | |
| Color contrast | WCAG AA minimum |  | |
| Focus visible | Tab navigation works |  | |
| ARIA labels | Buttons/links labeled |  | |

---

## How to Test

### Prerequisites
```bash
# Already running - verify:
docker-compose ps
# Should show: Up (healthy) on 0.0.0.0:80->80/tcp
```

### Browser Testing Steps
1. Open **Chrome** at `http://localhost`
2. Open **DevTools** (F12) → **Console** tab (check for errors)
3. Open **DevTools** → **Network** tab (monitor requests)
4. Test each page in the test cases above
5. Test **mobile viewport**: DevTools → Device toolbar (Ctrl+Shift+M) → iPhone 14 / iPad

### Quick Navigation URLs
| Page | URL |
|------|-----|
| Home | `http://localhost/` |
| Products | `http://localhost/products` |
| Product Detail | `http://localhost/product/<id>` (get ID from product list) |
| Search | `http://localhost/search?q=cat` |
| Compare | `http://localhost/compare?ids=<id1>,<id2>` |
| Login | `http://localhost/login` |

---

## Known Issues (v0.1.2 Image)

| Issue | Status |
|-------|--------|
| `/login` returns 404 | ❌ Known - vhost configs not in v0.1.2 |
| `/logout` returns 404 | ❌ Known |
| `/callback` returns 404 | ❌ Known |
| OIDC flow untested | ❌ Blocked by above |

---

## Reporting Format

For each test, report:
```
Test: 1 - Homepage
Status: PASS / FAIL
Page: http://localhost/
Console Errors: None / List errors
Network: All 200 / List failed requests
Viewport: Desktop 1440px / Mobile 375px
Notes: <observations>
```

Example:
```
Test: 3 - Product Detail
Status: PASS
Page: http://localhost/product/abc123
Console Errors: None
Network: All 200 (including product API call)
Viewport: Desktop 1440px
Notes: Image carousel works, nutrition table renders correctly, related products shown
```