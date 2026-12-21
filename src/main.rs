use axum::{
    extract::{Path, Query, State},
    http::{header::AUTHORIZATION, Request, StatusCode},
    middleware::{self, Next},
    response::Response,
    routing::get,
    Json, Router,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{sqlite::SqlitePoolOptions, FromRow, QueryBuilder, Sqlite, SqlitePool};
use std::{collections::HashSet, fs, sync::Arc};
use tower_http::cors::CorsLayer;

type ApiError = (StatusCode, String);

#[derive(Clone)]
struct AppState {
    pool: SqlitePool,
    api_keys: Option<Arc<HashSet<String>>>,
}

#[derive(Serialize, Deserialize, FromRow)]
struct Wine {
    id: i64,
    name: Option<String>,
    region: Option<String>,
    variety: Option<String>,
    rating: Option<f64>,
    notes: Option<String>,
}

#[derive(Deserialize, Default)]
struct Filters {
    region: Option<String>,
    variety: Option<String>,
    min_rating: Option<f64>,
    max_rating: Option<f64>,
    q: Option<String>,
    sort: Option<String>,
    limit: Option<i64>,
}

#[derive(Deserialize)]
struct SearchParams {
    q: String,
}

fn db_err(e: sqlx::Error) -> ApiError {
    (StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
}

fn load_api_keys_from_env() -> Option<Arc<HashSet<String>>> {
    let path = std::env::var("API_KEYS_FILE").ok()?;
    let content = fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("failed to read API_KEYS_FILE ({path}): {e}"));

    let keys: HashSet<String> = content
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(ToOwned::to_owned)
        .collect();

    Some(Arc::new(keys))
}

async fn api_key_auth(
    State(state): State<AppState>,
    req: Request<axum::body::Body>,
    next: Next,
) -> Result<Response, ApiError> {
    let Some(valid_keys) = &state.api_keys else {
        return Ok(next.run(req).await);
    };

    let auth_header = req
        .headers()
        .get(AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .ok_or((
            StatusCode::UNAUTHORIZED,
            "missing Authorization header".into(),
        ))?;

    let token = auth_header
        .strip_prefix("Bearer ")
        .or_else(|| auth_header.strip_prefix("ApiKey "))
        .map(str::trim)
        .ok_or((
            StatusCode::UNAUTHORIZED,
            "invalid Authorization header format".into(),
        ))?;

    if !valid_keys.contains(token) {
        return Err((StatusCode::UNAUTHORIZED, "invalid API key".into()));
    }

    Ok(next.run(req).await)
}

async fn fetch_wines(pool: &SqlitePool, f: &Filters) -> Result<Vec<Wine>, ApiError> {
    let order = match f.sort.as_deref() {
        None => "id ASC",
        Some("rating") => "rating ASC",
        Some("-rating") => "rating DESC",
        Some("name") => "name ASC",
        Some("-name") => "name DESC",
        Some(_) => {
            return Err((
                StatusCode::BAD_REQUEST,
                "sort must be one of: rating, -rating, name, -name".into(),
            ))
        }
    };
    let limit = f.limit.unwrap_or(100).clamp(1, 1000);

    let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new(
        "SELECT id, name, region, variety, rating, notes FROM wine_ratings WHERE 1=1",
    );
    if let Some(v) = &f.region {
        qb.push(" AND region = ").push_bind(v.clone());
    }
    if let Some(v) = &f.variety {
        qb.push(" AND variety = ").push_bind(v.clone());
    }
    if let Some(v) = f.min_rating {
        qb.push(" AND rating >= ").push_bind(v);
    }
    if let Some(v) = f.max_rating {
        qb.push(" AND rating <= ").push_bind(v);
    }
    if let Some(q) = &f.q {
        let pat = format!("%{q}%");
        qb.push(" AND (name LIKE ").push_bind(pat.clone());
        qb.push(" OR notes LIKE ").push_bind(pat);
        qb.push(")");
    }
    qb.push(" ORDER BY ").push(order);
    qb.push(" LIMIT ").push_bind(limit);

    qb.build_query_as::<Wine>()
        .fetch_all(pool)
        .await
        .map_err(db_err)
}

async fn health() -> Json<Value> {
    Json(json!({ "status": "ok" }))
}

async fn list_wines(
    State(state): State<AppState>,
    Query(f): Query<Filters>,
) -> Result<Json<Vec<Wine>>, ApiError> {
    fetch_wines(&state.pool, &f).await.map(Json)
}

async fn get_wine(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Wine>, ApiError> {
    sqlx::query_as::<_, Wine>(
        "SELECT id, name, region, variety, rating, notes FROM wine_ratings WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await
    .map_err(db_err)?
    .map(Json)
    .ok_or((StatusCode::NOT_FOUND, "wine not found".into()))
}

async fn search_wines(
    State(state): State<AppState>,
    Query(p): Query<SearchParams>,
) -> Result<Json<Vec<Wine>>, ApiError> {
    let f = Filters {
        q: Some(p.q),
        ..Default::default()
    };
    fetch_wines(&state.pool, &f).await.map(Json)
}

async fn list_regions(State(state): State<AppState>) -> Result<Json<Vec<String>>, ApiError> {
    sqlx::query_scalar(
        "SELECT DISTINCT region FROM wine_ratings WHERE region IS NOT NULL ORDER BY region",
    )
    .fetch_all(&state.pool)
    .await
    .map(Json)
    .map_err(db_err)
}

async fn list_varieties(State(state): State<AppState>) -> Result<Json<Vec<String>>, ApiError> {
    sqlx::query_scalar(
        "SELECT DISTINCT variety FROM wine_ratings WHERE variety IS NOT NULL ORDER BY variety",
    )
    .fetch_all(&state.pool)
    .await
    .map(Json)
    .map_err(db_err)
}

async fn wines_by_region(
    State(state): State<AppState>,
    Path(region): Path<String>,
    Query(mut f): Query<Filters>,
) -> Result<Json<Vec<Wine>>, ApiError> {
    f.region = Some(region);
    fetch_wines(&state.pool, &f).await.map(Json)
}

async fn wines_by_variety(
    State(state): State<AppState>,
    Path(variety): Path<String>,
    Query(mut f): Query<Filters>,
) -> Result<Json<Vec<Wine>>, ApiError> {
    f.variety = Some(variety);
    fetch_wines(&state.pool, &f).await.map(Json)
}

pub fn create_app_with_keys(pool: SqlitePool, api_keys: Option<Arc<HashSet<String>>>) -> Router {
    let state = AppState { pool, api_keys };

    let protected_routes = Router::new()
        .route("/wines", get(list_wines))
        .route("/wines/search", get(search_wines))
        .route("/wines/:id", get(get_wine))
        .route("/regions", get(list_regions))
        .route("/regions/:region/wines", get(wines_by_region))
        .route("/varieties", get(list_varieties))
        .route("/varieties/:variety/wines", get(wines_by_variety))
        .route_layer(middleware::from_fn_with_state(state.clone(), api_key_auth));

    Router::new()
        .route("/health", get(health))
        .merge(protected_routes)
        .layer(CorsLayer::permissive())
        .with_state(state)
}

pub fn create_app(pool: SqlitePool) -> Router {
    let api_keys = load_api_keys_from_env();
    create_app_with_keys(pool, api_keys)
}

#[tokio::main]
async fn main() {
    let pool = SqlitePoolOptions::new()
        .max_connections(5)
        .connect("sqlite:wine_ratings.db")
        .await
        .expect("failed to connect to sqlite:wine_ratings.db");

    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000")
        .await
        .expect("failed to bind 0.0.0.0:3000");
    axum::serve(listener, create_app(pool)).await.unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;
    use axum_test::TestServer;

    async fn test_pool() -> SqlitePool {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();

        sqlx::query(
            "CREATE TABLE wine_ratings (
                id INTEGER PRIMARY KEY, name TEXT, region TEXT,
                variety TEXT, rating REAL, notes TEXT)",
        )
        .execute(&pool)
        .await
        .unwrap();

        let rows = [
            (
                1,
                "Alpha Red",
                "California",
                "Red Wine",
                90.0,
                "bold cherry notes",
            ),
            (
                2,
                "Beta White",
                "Oregon",
                "White Wine",
                85.5,
                "crisp citrus",
            ),
            (
                3,
                "Gamma Red",
                "Mendocino, California",
                "Red Wine",
                92.0,
                "bourbon barrel oak",
            ),
            (
                4,
                "Delta Rose",
                "California",
                "Rose Wine",
                88.0,
                "light berry",
            ),
        ];
        for (id, name, region, variety, rating, notes) in rows {
            sqlx::query(
                "INSERT INTO wine_ratings (id, name, region, variety, rating, notes)
                 VALUES (?, ?, ?, ?, ?, ?)",
            )
            .bind(id)
            .bind(name)
            .bind(region)
            .bind(variety)
            .bind(rating)
            .bind(notes)
            .execute(&pool)
            .await
            .unwrap();
        }

        pool
    }

    async fn test_server() -> TestServer {
        let pool = test_pool().await;
        TestServer::new(create_app_with_keys(pool, None)).unwrap()
    }

    fn ids(wines: &[Wine]) -> Vec<i64> {
        wines.iter().map(|w| w.id).collect()
    }

    #[tokio::test]
    async fn api_key_middleware_rejects_missing_and_invalid_keys() {
        let pool = test_pool().await;
        let keys = Arc::new(HashSet::from(["test-key-123".to_string()]));
        let server = TestServer::new(create_app_with_keys(pool, Some(keys))).unwrap();

        server.get("/health").await.assert_status_ok();
        server
            .get("/wines")
            .await
            .assert_status(StatusCode::UNAUTHORIZED);
        server
            .get("/wines")
            .add_header(AUTHORIZATION, HeaderValue::from_static("Bearer wrong-key"))
            .await
            .assert_status(StatusCode::UNAUTHORIZED);
        server
            .get("/wines")
            .add_header(
                AUTHORIZATION,
                HeaderValue::from_static("Bearer test-key-123"),
            )
            .await
            .assert_status_ok();
    }

    #[tokio::test]
    async fn health_returns_ok() {
        let server = test_server().await;
        let res = server.get("/health").await;
        res.assert_status_ok();
        assert_eq!(res.json::<Value>(), json!({ "status": "ok" }));
    }

    #[tokio::test]
    async fn wines_lists_all() {
        let server = test_server().await;
        let res = server.get("/wines").await;
        res.assert_status_ok();
        let wines: Vec<Wine> = res.json();
        assert_eq!(ids(&wines), vec![1, 2, 3, 4]);
        assert_eq!(wines[0].name.as_deref(), Some("Alpha Red"));
    }

    #[tokio::test]
    async fn wines_filter_by_region_is_exact() {
        let server = test_server().await;
        let wines: Vec<Wine> = server
            .get("/wines")
            .add_query_param("region", "California")
            .await
            .json();
        assert_eq!(ids(&wines), vec![1, 4]);
    }

    #[tokio::test]
    async fn wines_filter_by_variety() {
        let server = test_server().await;
        let wines: Vec<Wine> = server
            .get("/wines")
            .add_query_param("variety", "Red Wine")
            .await
            .json();
        assert_eq!(ids(&wines), vec![1, 3]);
    }

    #[tokio::test]
    async fn wines_filter_by_min_rating() {
        let server = test_server().await;
        let wines: Vec<Wine> = server
            .get("/wines")
            .add_query_param("min_rating", "90")
            .await
            .json();
        assert_eq!(ids(&wines), vec![1, 3]);
    }

    #[tokio::test]
    async fn wines_filter_by_max_rating() {
        let server = test_server().await;
        let wines: Vec<Wine> = server
            .get("/wines")
            .add_query_param("max_rating", "88")
            .await
            .json();
        assert_eq!(ids(&wines), vec![2, 4]);
    }

    #[tokio::test]
    async fn wines_combined_filters() {
        let server = test_server().await;
        let wines: Vec<Wine> = server
            .get("/wines")
            .add_query_param("region", "California")
            .add_query_param("min_rating", "89")
            .await
            .json();
        assert_eq!(ids(&wines), vec![1]);
    }

    #[tokio::test]
    async fn wines_sort_options() {
        let server = test_server().await;
        for (sort, expected) in [
            ("rating", vec![2, 4, 1, 3]),
            ("-rating", vec![3, 1, 4, 2]),
            ("name", vec![1, 2, 4, 3]),
            ("-name", vec![3, 4, 2, 1]),
        ] {
            let wines: Vec<Wine> = server
                .get("/wines")
                .add_query_param("sort", sort)
                .await
                .json();
            assert_eq!(ids(&wines), expected, "sort={sort}");
        }
    }

    #[tokio::test]
    async fn wines_invalid_sort_is_bad_request() {
        let server = test_server().await;
        server
            .get("/wines")
            .add_query_param("sort", "bogus")
            .await
            .assert_status_bad_request();
    }

    #[tokio::test]
    async fn wines_invalid_rating_is_bad_request() {
        let server = test_server().await;
        server
            .get("/wines")
            .add_query_param("min_rating", "abc")
            .await
            .assert_status_bad_request();
    }

    #[tokio::test]
    async fn wines_limit() {
        let server = test_server().await;
        let wines: Vec<Wine> = server
            .get("/wines")
            .add_query_param("limit", "2")
            .await
            .json();
        assert_eq!(ids(&wines), vec![1, 2]);
    }

    #[tokio::test]
    async fn wines_q_filter_matches_name_and_notes() {
        let server = test_server().await;
        let wines: Vec<Wine> = server
            .get("/wines")
            .add_query_param("q", "bourbon")
            .await
            .json();
        assert_eq!(ids(&wines), vec![3]);
    }

    #[tokio::test]
    async fn search_matches_notes_case_insensitively() {
        let server = test_server().await;
        let wines: Vec<Wine> = server
            .get("/wines/search")
            .add_query_param("q", "CHERRY")
            .await
            .json();
        assert_eq!(ids(&wines), vec![1]);
    }

    #[tokio::test]
    async fn search_matches_name() {
        let server = test_server().await;
        let wines: Vec<Wine> = server
            .get("/wines/search")
            .add_query_param("q", "beta")
            .await
            .json();
        assert_eq!(ids(&wines), vec![2]);
    }

    #[tokio::test]
    async fn search_without_matches_returns_empty_list() {
        let server = test_server().await;
        let res = server
            .get("/wines/search")
            .add_query_param("q", "zzz")
            .await;
        res.assert_status_ok();
        assert!(res.json::<Vec<Wine>>().is_empty());
    }

    #[tokio::test]
    async fn search_requires_q() {
        let server = test_server().await;
        server
            .get("/wines/search")
            .await
            .assert_status_bad_request();
    }

    #[tokio::test]
    async fn wine_by_id_found() {
        let server = test_server().await;
        let res = server.get("/wines/3").await;
        res.assert_status_ok();
        let wine: Wine = res.json();
        assert_eq!(wine.id, 3);
        assert_eq!(wine.name.as_deref(), Some("Gamma Red"));
        assert_eq!(wine.region.as_deref(), Some("Mendocino, California"));
        assert_eq!(wine.variety.as_deref(), Some("Red Wine"));
        assert_eq!(wine.rating, Some(92.0));
    }

    #[tokio::test]
    async fn wine_by_id_not_found() {
        let server = test_server().await;
        server.get("/wines/999").await.assert_status_not_found();
    }

    #[tokio::test]
    async fn wine_by_non_numeric_id_is_bad_request() {
        let server = test_server().await;
        server.get("/wines/abc").await.assert_status_bad_request();
    }

    #[tokio::test]
    async fn regions_lists_distinct_sorted() {
        let server = test_server().await;
        let res = server.get("/regions").await;
        res.assert_status_ok();
        assert_eq!(
            res.json::<Vec<String>>(),
            vec!["California", "Mendocino, California", "Oregon"]
        );
    }

    #[tokio::test]
    async fn wines_by_region() {
        let server = test_server().await;
        let wines: Vec<Wine> = server.get("/regions/California/wines").await.json();
        assert_eq!(ids(&wines), vec![1, 4]);
    }

    #[tokio::test]
    async fn wines_by_region_with_extra_filter() {
        let server = test_server().await;
        let wines: Vec<Wine> = server
            .get("/regions/California/wines")
            .add_query_param("variety", "Red Wine")
            .await
            .json();
        assert_eq!(ids(&wines), vec![1]);
    }

    #[tokio::test]
    async fn wines_by_region_url_encoded() {
        let server = test_server().await;
        let wines: Vec<Wine> = server
            .get("/regions/Mendocino%2C%20California/wines")
            .await
            .json();
        assert_eq!(ids(&wines), vec![3]);
    }

    #[tokio::test]
    async fn varieties_lists_distinct_sorted() {
        let server = test_server().await;
        let res = server.get("/varieties").await;
        res.assert_status_ok();
        assert_eq!(
            res.json::<Vec<String>>(),
            vec!["Red Wine", "Rose Wine", "White Wine"]
        );
    }

    #[tokio::test]
    async fn wines_by_variety() {
        let server = test_server().await;
        let wines: Vec<Wine> = server.get("/varieties/Red%20Wine/wines").await.json();
        assert_eq!(ids(&wines), vec![1, 3]);
    }

    #[tokio::test]
    async fn wines_by_variety_with_extra_filter() {
        let server = test_server().await;
        let wines: Vec<Wine> = server
            .get("/varieties/Red%20Wine/wines")
            .add_query_param("region", "California")
            .await
            .json();
        assert_eq!(ids(&wines), vec![1]);
    }
}
