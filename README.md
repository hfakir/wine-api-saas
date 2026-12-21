# wine-api-saas

- **Live Demo / Landing Page:** https://hfakir.github.io/wine-api-saas/
- **API Docs:** https://hfakir.github.io/wine-api-saas/docs.html
- **Auth:** Send `Authorization: Bearer <API_KEY>` on wine endpoints (`/health` is public).

# Wine Ratings API: GET Endpoints

## Wines

### `GET /wines`

List wines, with optional filtering via query parameters.

| Param        | Type   | Description                                          |
| :----------- | :----- | :--------------------------------------------------- |
| `region`     | string | Exact match on region (e.g. `Mendocino, California`) |
| `variety`    | string | Exact match on variety (e.g. `Red Wine`)             |
| `min_rating` | float  | Rating >= value                                      |
| `max_rating` | float  | Rating <= value                                      |
| `q`          | string | Case-insensitive search across `name` and `notes`    |
| `sort`       | string | `rating`, `-rating`, `name`, `-name`                 |
| `limit`      | int    | Max results (optional safety cap, e.g. default 100)  |

**Examples:**

- `GET /wines?region=California&variety=Red Wine`
- `GET /wines?min_rating=90&sort=-rating`
- `GET /wines?q=bourbon`

### `GET /wines/search?q=...`

Optional convenience alias for `/wines?q=...`. Skip it if you'd rather keep a single listing endpoint.

## Regions

### `GET /regions`

List all distinct regions.

### `GET /regions/{region}/wines`

List wines in a region. Supports the same filters as `/wines` (except `region`).

`GET /regions/California/wines?variety=Red Wine`

Region values contain commas and spaces (`Mendocino, California`), so URL-encode the path segment (`Mendocino%2C%20California`).

## Varieties

### `GET /varieties`

List all distinct varieties.

### `GET /varieties/{variety}/wines`

List wines of a given variety. Supports the same filters as `/wines` (except `variety`).

`GET /varieties/Red%20Wine/wines?region=California`

## Meta

### `GET /health`

Simple liveness check returning `{"status": "ok"}`.

## Suggested Response Shape

```json
{
  "name": "1000 Stories Bourbon Barrel Aged Batch Blue Carignan 2016",
  "region": "Mendocino, California",
  "variety": "Red Wine",
  "rating": 91.0,
  "notes": "This is a very special, limited release..."
}
```
