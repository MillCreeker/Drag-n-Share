use axum::{
    extract::{Path, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};

use tokio::net::TcpListener;

use axum_client_ip::{ClientIp, ClientIpSource};

use serde::{Deserialize, Serialize};
use serde_json::json;

use redis::aio::ConnectionManager;

use std::net::SocketAddr;

use env_logger::Env;
use log::info;

/// New sessions per client IP per hour (replaces "one session per IP", S-3).
const SESSIONS_PER_IP: i64 = 10;
const SESSIONS_PER_IP_WINDOW_SECS: i64 = 60 * 60;
/// Wrong access codes per IP and session before that IP has to wait.
const WRONG_CODES_PER_IP: i64 = 5;
const WRONG_CODES_PER_IP_WINDOW_SECS: i64 = 60;
/// Wrong access codes per session (from all IPs) before the code is replaced (SEC-12).
const WRONG_CODES_PER_SESSION: i64 = 20;
const WRONG_CODES_PER_SESSION_WINDOW_SECS: i64 = 10 * 60;

#[tokio::main]
async fn main() {
    env_logger::Builder::from_env(Env::default().default_filter_or("info")).init();

    dotenvy::dotenv().ok();

    let redis_connection_manager: ConnectionManager = utils::get_redis_connection_manager()
        .await
        .expect("Error connecting to Redis");
    info!("Connected to Redis");

    let listener = TcpListener::bind("0.0.0.0:7878").await.unwrap();
    info!("Listening on: {}", listener.local_addr().unwrap());

    let app = app(
        redis_connection_manager,
        utils::allowed_origins(),
        utils::client_ip_source(),
    );

    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await
    .expect("Error serving application");
}

fn app(rcm: ConnectionManager, origins: Vec<HeaderValue>, ip_source: ClientIpSource) -> Router {
    Router::new()
        .route("/", get(ping))
        .route("/session", get(get_session).post(create_session))
        .route("/idForName/{session_name}", get(get_id_for_session_name))
        .route("/access/{session_id}", get(join_session))
        .route(
            "/session/{session_id}",
            get(get_session_metadata)
                .put(update_session)
                .delete(delete_session),
        )
        .route("/session/{session_id}/code", post(rotate_code))
        .route("/session/{session_id}/keepalive", post(keep_alive))
        .route(
            "/files/{session_id}",
            get(get_all_file_metadata_in_session).post(add_files),
        )
        .route(
            "/files/{session_id}/{file_name}",
            get(get_file_metadata).delete(delete_file),
        )
        .with_state(rcm)
        .layer(utils::cors_layer(origins))
        .layer(ip_source.into_extension())
}

type ApiResult = Result<(StatusCode, String), (StatusCode, String)>;

fn ok(status: StatusCode, response: serde_json::Value) -> ApiResult {
    Ok((
        status,
        json!({
            "success": true,
            "response": response
        })
        .to_string(),
    ))
}

fn too_many_requests(message: &str, retry_after_secs: i64) -> Response {
    let mut response =
        utils::error_response(StatusCode::TOO_MANY_REQUESTS, message).into_response();
    if let Ok(value) = HeaderValue::from_str(&retry_after_secs.max(1).to_string()) {
        response.headers_mut().insert(header::RETRY_AFTER, value);
    }
    response
}

async fn ping() -> ApiResult {
    ok(StatusCode::OK, json!(utils::get_current_timestamp()))
}

/// Current access code of a session; it rotates every minute (S-1).
fn code_info(secret: &str) -> serde_json::Value {
    json!({
        "accessCode": utils::access_code(secret, utils::current_code_window()),
        "codeExpiresIn": utils::seconds_until_code_rotation(),
    })
}

/// Read-only: returns the host's session with the current access code.
async fn get_session(rcm: State<ConnectionManager>, headers: HeaderMap) -> ApiResult {
    let claims = utils::decode_jwt_from_header(&headers)?;
    let session_id = claims.aud;

    utils::check_session_exists(rcm.clone(), &session_id).await?;
    utils::check_user_is_host(&headers, &session_id)?;

    let key = format!("session:{}", session_id);
    let session_name = utils::redis_handler::hget(rcm.clone(), &key, "name").await?;
    let secret = utils::redis_handler::hget(rcm.clone(), &key, "code.secret").await?;
    let forced_rotations: i64 =
        utils::redis_handler::hget(rcm.clone(), &key, "code.forced.rotations")
            .await
            .unwrap_or_default()
            .parse()
            .unwrap_or(0);

    let mut response = code_info(&secret);
    response["sessionName"] = json!(session_name);
    response["sessionId"] = json!(session_id);
    response["forcedCodeRotations"] = json!(forced_rotations);

    ok(StatusCode::OK, response)
}

async fn create_session(
    rcm: State<ConnectionManager>,
    client_ip: ClientIp,
) -> Result<(StatusCode, String), Response> {
    let key = format!("rate.sessions:{}", &client_ip.0);
    let count = utils::redis_handler::incr_window(rcm.clone(), &key, SESSIONS_PER_IP_WINDOW_SECS)
        .await
        .map_err(IntoResponse::into_response)?;
    if count > SESSIONS_PER_IP {
        let retry_after = utils::redis_handler::ttl(rcm.clone(), &key)
            .await
            .unwrap_or(SESSIONS_PER_IP_WINDOW_SECS);
        return Err(too_many_requests(
            "too many new sessions from your network, try again later",
            retry_after,
        ));
    }

    create_session_inner(rcm)
        .await
        .map_err(IntoResponse::into_response)
}

async fn create_session_inner(rcm: State<ConnectionManager>) -> ApiResult {
    let session_id = utils::get_uuid();
    let user_id = utils::get_uuid();
    let jwt = utils::create_jwt(&session_id, &user_id, true)?;
    let secret = utils::new_code_secret();

    // Claim a free name atomically; retry if a concurrent request took the same one.
    let mut session_name = None;
    for _ in 0..10 {
        let candidate = utils::get_random_dragon_name(rcm.clone()).await?;
        let key = utils::name_key(&candidate);
        if utils::redis_handler::set_nx(rcm.clone(), &key, &session_id, None).await? {
            session_name = Some(candidate);
            break;
        }
    }
    let session_name = session_name.ok_or_else(|| {
        utils::error_response(StatusCode::SERVICE_UNAVAILABLE, "please try again")
    })?;

    let key = format!("session:{}", session_id);
    let items = [
        ("name", session_name.as_str()),
        ("code.secret", secret.as_str()),
        ("host.id", user_id.as_str()),
    ];
    utils::redis_handler::hset_multiple(rcm.clone(), &key, &items, None).await?;

    let key = format!("users:{}", session_id);
    utils::redis_handler::sadd(rcm.clone(), &key, &user_id, None).await?;

    let mut response = code_info(&secret);
    response["sessionName"] = json!(session_name);
    response["sessionId"] = json!(session_id);
    response["jwt"] = json!(jwt);

    ok(StatusCode::CREATED, response)
}

async fn get_id_for_session_name(
    rcm: State<ConnectionManager>,
    Path(session_name): Path<String>,
) -> ApiResult {
    let not_found = || utils::error_response(StatusCode::NOT_FOUND, "session name not found");

    let session_name = utils::validate_session_name(&session_name).map_err(|_| not_found())?;
    let key = utils::name_key(&session_name);

    if !utils::redis_handler::exists(rcm.clone(), &key).await? {
        return Err(not_found());
    }

    let session_id = utils::redis_handler::get(rcm, &key).await?;

    ok(StatusCode::OK, json!({ "sessionId": session_id }))
}

async fn get_session_metadata(
    rcm: State<ConnectionManager>,
    Path(session_id): Path<String>,
) -> ApiResult {
    utils::check_session_exists(rcm.clone(), &session_id).await?;

    let key = format!("session:{}", session_id);
    let session_name = utils::redis_handler::hget(rcm.clone(), &key, "name").await?;

    ok(StatusCode::OK, json!({ "sessionName": session_name }))
}

/// Guest enters the access code (plain digits in the `Authorization` header) and gets a JWT.
async fn join_session(
    rcm: State<ConnectionManager>,
    client_ip: ClientIp,
    headers: HeaderMap,
    Path(session_id): Path<String>,
) -> Result<(StatusCode, String), Response> {
    utils::check_session_exists(rcm.clone(), &session_id)
        .await
        .map_err(IntoResponse::into_response)?;

    let ip_key = format!("access.attempts:{}:{}", session_id, client_ip.0);
    let attempts: i64 = utils::redis_handler::get(rcm.clone(), &ip_key)
        .await
        .map_err(IntoResponse::into_response)?
        .parse()
        .unwrap_or(0);
    if attempts >= WRONG_CODES_PER_IP {
        let retry_after = utils::redis_handler::ttl(rcm.clone(), &ip_key)
            .await
            .unwrap_or(WRONG_CODES_PER_IP_WINDOW_SECS);
        return Err(too_many_requests("too many attempts", retry_after));
    }

    let code: String = utils::get_header(&headers, "authorization")
        .map_err(IntoResponse::into_response)?
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();

    let key = format!("session:{}", session_id);
    let secret = utils::redis_handler::hget(rcm.clone(), &key, "code.secret")
        .await
        .map_err(IntoResponse::into_response)?;

    if code.len() != 6 || !utils::code_matches(&secret, &code, utils::current_code_window()) {
        utils::redis_handler::incr_window(rcm.clone(), &ip_key, WRONG_CODES_PER_IP_WINDOW_SECS)
            .await
            .map_err(IntoResponse::into_response)?;
        register_wrong_code_for_session(rcm, &session_id)
            .await
            .map_err(IntoResponse::into_response)?;

        return Err(
            utils::error_response(StatusCode::UNAUTHORIZED, "invalid access code").into_response(),
        );
    }

    let user_id = utils::get_uuid();
    let jwt = utils::create_jwt(&session_id, &user_id, false).map_err(IntoResponse::into_response)?;

    let key = format!("users:{}", session_id);
    utils::redis_handler::sadd(rcm.clone(), &key, &user_id, None)
        .await
        .map_err(IntoResponse::into_response)?;
    utils::prolong_session(rcm, &session_id).await;

    ok(StatusCode::OK, json!({ "jwt": jwt })).map_err(IntoResponse::into_response)
}

/// Counts wrong codes for a session from all IPs; after too many, the code is replaced so that
/// guessing has to start over. The host sees the count of forced rotations (SEC-12).
async fn register_wrong_code_for_session(
    rcm: State<ConnectionManager>,
    session_id: &str,
) -> Result<(), (StatusCode, String)> {
    let key = format!("access.fails:{}", session_id);
    let fails =
        utils::redis_handler::incr_window(rcm.clone(), &key, WRONG_CODES_PER_SESSION_WINDOW_SECS)
            .await?;
    if fails < WRONG_CODES_PER_SESSION {
        return Ok(());
    }

    utils::redis_handler::del(rcm.clone(), &key).await?;
    let session_key = format!("session:{}", session_id);
    let secret = utils::new_code_secret();
    utils::redis_handler::hset_multiple(rcm.clone(), &session_key, &[("code.secret", &secret)], None)
        .await?;
    utils::redis_handler::hincr(rcm, &session_key, "code.forced.rotations").await?;
    info!("Access code of session {} replaced after too many wrong codes", session_id);

    Ok(())
}

/// Host requests a new access code right away.
async fn rotate_code(
    rcm: State<ConnectionManager>,
    headers: HeaderMap,
    Path(session_id): Path<String>,
) -> ApiResult {
    utils::check_session_exists(rcm.clone(), &session_id).await?;
    utils::check_user_is_host(&headers, &session_id)?;

    let key = format!("session:{}", session_id);
    let secret = utils::new_code_secret();
    utils::redis_handler::hset_multiple(rcm.clone(), &key, &[("code.secret", &secret)], None)
        .await?;
    utils::prolong_session(rcm, &session_id).await;

    ok(StatusCode::OK, code_info(&secret))
}

/// Called every minute while a host or guest page is open: keeps the session alive (S-2) and
/// renews the caller's JWT, so access lasts as long as the session (A-6).
async fn keep_alive(
    rcm: State<ConnectionManager>,
    headers: HeaderMap,
    Path(session_id): Path<String>,
) -> ApiResult {
    utils::check_session_exists(rcm.clone(), &session_id).await?;
    let user = utils::check_user_is_in_session(&headers, &session_id)?;

    utils::prolong_session(rcm, &session_id).await;
    let jwt = utils::create_jwt(&session_id, &user.id, user.is_host)?;

    ok(StatusCode::OK, json!({ "jwt": jwt }))
}

#[derive(Deserialize)]
struct SessionNameBody {
    name: String,
}

async fn update_session(
    rcm: State<ConnectionManager>,
    headers: HeaderMap,
    Path(session_id): Path<String>,
    Json(session_name_body): Json<SessionNameBody>,
) -> ApiResult {
    utils::check_session_exists(rcm.clone(), &session_id).await?;
    utils::check_user_is_host(&headers, &session_id)?;

    let new_name = utils::validate_session_name(&session_name_body.name)
        .map_err(|message| utils::error_response(StatusCode::BAD_REQUEST, message))?;

    let key = format!("session:{}", session_id);
    let old_name = utils::redis_handler::hget(rcm.clone(), &key, "name").await?;

    let old_name_key = utils::name_key(&old_name);
    let new_name_key = utils::name_key(&new_name);
    if new_name_key != old_name_key {
        if !utils::redis_handler::set_nx(rcm.clone(), &new_name_key, &session_id, None).await? {
            return Err(utils::error_response(
                StatusCode::CONFLICT,
                "this name is already in use",
            ));
        }
        utils::redis_handler::del(rcm.clone(), &old_name_key).await?;
    }

    utils::redis_handler::hset_multiple(rcm.clone(), &key, &[("name", &new_name)], None).await?;
    utils::prolong_session(rcm, &session_id).await;

    ok(StatusCode::OK, json!({ "sessionName": new_name }))
}

/// Deletes the session and every key that belongs to it (S-6).
async fn delete_session(
    rcm: State<ConnectionManager>,
    headers: HeaderMap,
    Path(session_id): Path<String>,
) -> ApiResult {
    utils::check_session_exists(rcm.clone(), &session_id).await?;
    utils::check_user_is_host(&headers, &session_id)?;

    utils::delete_session_keys(rcm, &session_id).await?;

    ok(StatusCode::OK, json!("successfully deleted session"))
}
#[derive(Serialize)]
struct FileMetadataResponse {
    name: String,
    size: u64,
    is_owner: bool,
}

async fn get_all_file_metadata_in_session(
    rcm: State<ConnectionManager>,
    // client_ip: ClientIp,
    headers: HeaderMap,
    Path(session_id): Path<String>,
) -> Result<(StatusCode, String), (StatusCode, String)> {
    // utils::handle_call_rate_limit(rcm.clone(), &client_ip).await?;
    utils::check_session_exists(rcm.clone(), &session_id).await?;

    let user = utils::check_user_is_in_session(&headers, &session_id)?;

    let mut files: Vec<FileMetadataResponse> = Vec::new();

    let key = format!("files:{}", session_id);
    let file_names = utils::redis_handler::smembers(rcm.clone(), &key).await?;

    for file_name in file_names {
        let file = utils::redis_handler::hgetall(
            rcm.clone(),
            &format!("files:{}:{}", &session_id, &file_name),
        )
        .await?;

        if file.len() != 6 {
            continue;
        }

        let filename = match utils::get_hash_value(&file, "name") {
            None => continue,
            Some(name) => name,
        };

        let size = match utils::get_hash_value(&file, "size") {
            None => continue,
            Some(size) => size,
        };

        let owner_id = match utils::get_hash_value(&file, "owner.id") {
            None => continue,
            Some(id) => id,
        };

        let file = FileMetadataResponse {
            name: filename,
            size: size.parse().unwrap_or(0),
            is_owner: owner_id == user.id,
        };
        files.push(file);
    }

    Ok((
        StatusCode::OK,
        json!({
            "success": true,
            "response": files
        })
        .to_string(),
    ))
}

struct FileMetadata {
    name: String,
    size: u64,
    owner_id: String,
}

#[derive(Deserialize)]
struct FileMetadataBody {
    name: String,
    size: u64,
}

async fn add_files(
    rcm: State<ConnectionManager>,
    // client_ip: ClientIp,
    headers: HeaderMap,
    Path(session_id): Path<String>,
    Json(files): Json<Vec<FileMetadataBody>>,
) -> Result<(StatusCode, String), (StatusCode, String)> {
    // utils::handle_call_rate_limit(rcm.clone(), &client_ip).await?;
    utils::check_session_exists(rcm.clone(), &session_id).await?;

    let user = utils::check_user_is_in_session(&headers, &session_id)?;

    let mut new_files: Vec<FileMetadata> = Vec::new();

    let key = format!("files:{}", session_id);

    for file in files {
        if utils::redis_handler::sismember(rcm.clone(), &key, &file.name).await? {
            return Err((
                StatusCode::BAD_REQUEST,
                json!({
                    "success": false,
                    "response": {
                        "message": format!("file \"{}\" already exists", &file.name),
                        "file": &file.name
                    }
                })
                .to_string(),
            ));
        }

        new_files.push(FileMetadata {
            name: file.name,
            size: file.size,
            owner_id: user.id.clone(),
        });
    }

    if new_files.len() == 0 {
        return Err((
            StatusCode::BAD_REQUEST,
            json!({
                "success": false,
                "response": {
                    "message": "no files provided"
                }
            })
            .to_string(),
        ));
    }

    for file in new_files {
        let key = format!("files:{}:{}", &session_id, &file.name);
        let file_size = file.size.to_string();
        let items = [
            ("name", file.name.as_str()),
            ("size", file_size.as_str()),
            ("owner.id", file.owner_id.as_str()),
        ];
        utils::redis_handler::hset_multiple(rcm.clone(), &key, &items, None).await?;

        let key = format!("files:{}", &session_id);
        utils::redis_handler::sadd(rcm.clone(), &key, &file.name, None).await?;
    }

    Ok((
        StatusCode::OK,
        json!({
            "success": true,
            "response": "successfully added files"
        })
        .to_string(),
    ))
}

async fn get_file_metadata(
    rcm: State<ConnectionManager>,
    // client_ip: ClientIp,
    headers: HeaderMap,
    Path((session_id, file_name)): Path<(String, String)>,
) -> Result<(StatusCode, String), (StatusCode, String)> {
    // utils::handle_call_rate_limit(rcm.clone(), &client_ip).await?;
    utils::check_session_exists(rcm.clone(), &session_id).await?;

    let user = utils::check_user_is_in_session(&headers, &session_id)?;

    let key = format!("files:{}:{}", &session_id, &file_name);
    if !utils::redis_handler::exists(rcm.clone(), &key).await? {
        return Err((
            StatusCode::NOT_FOUND,
            json!({
                "success": false,
                "message": "file not found"
            })
            .to_string(),
        ));
    }

    let file_data = utils::redis_handler::hgetall(rcm, &key).await?;

    if file_data.len() != 6 {
        return Err((
            StatusCode::NOT_FOUND,
            json!({
                "success": false,
                "message": "file not found"
            })
            .to_string(),
        ));
    }

    let filename = match utils::get_hash_value(&file_data, "name") {
        None => {
            return Err((
                StatusCode::NOT_FOUND,
                json!({
                    "success": false,
                    "message": "file not found"
                })
                .to_string(),
            ))
        }
        Some(name) => name,
    };

    let size = match utils::get_hash_value(&file_data, "size") {
        None => {
            return Err((
                StatusCode::NOT_FOUND,
                json!({
                    "success": false,
                    "message": "file not found"
                })
                .to_string(),
            ))
        }
        Some(size) => size,
    };

    let owner_id = match utils::get_hash_value(&file_data, "owner.id") {
        None => {
            return Err((
                StatusCode::NOT_FOUND,
                json!({
                    "success": false,
                    "message": "file not found"
                })
                .to_string(),
            ))
        }
        Some(id) => id,
    };

    let file = FileMetadataResponse {
        name: filename,
        size: size.parse().unwrap_or(0),
        is_owner: owner_id == user.id,
    };

    Ok((
        StatusCode::OK,
        json!({
            "success": true,
            "response": file
        })
        .to_string(),
    ))
}

async fn delete_file(
    rcm: State<ConnectionManager>,
    // client_ip: ClientIp,
    headers: HeaderMap,
    Path((session_id, file_name)): Path<(String, String)>,
) -> Result<(StatusCode, String), (StatusCode, String)> {
    // utils::handle_call_rate_limit(rcm.clone(), &client_ip).await?;
    utils::check_session_exists(rcm.clone(), &session_id).await?;

    let user = utils::check_user_is_in_session(&headers, &session_id)?;

    let key = format!("files:{}:{}", &session_id, &file_name);
    if !utils::redis_handler::exists(rcm.clone(), &key).await? {
        return Err((
            StatusCode::NOT_FOUND,
            json!({
                "success": false,
                "message": "file not found"
            })
            .to_string(),
        ));
    }

    let user_id = utils::redis_handler::hget(rcm.clone(), &key, "owner.id").await?;

    if user.id == user_id || user.is_host {
        utils::redis_handler::del(rcm.clone(), &key).await?;

        let key = format!("files:{}", &session_id);
        utils::redis_handler::srem(rcm, &key, &file_name).await?;
    } else {
        return Err((
            StatusCode::FORBIDDEN,
            json!({
                "success": false,
                "message": "you are not allowed to delete this file"
            })
            .to_string(),
        ));
    }

    Ok((
        StatusCode::OK,
        json!({
            "success": true,
            "response": "successfully deleted file"
        })
        .to_string(),
    ))
}

// Integration tests against a real Valkey/Redis (DATABASE_HOST / DATABASE_PASSWORD).
// Ignored by default; run with `cargo test -- --include-ignored` (CI starts a Valkey service).
#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use http_body_util::BodyExt;
    use serde_json::Value;
    use std::sync::atomic::{AtomicU32, Ordering};
    use tower::ServiceExt;

    const ORIGIN: &str = "http://localhost";

    async fn test_app() -> Router {
        // SAFETY: set once before any test reads it; all tests use the same value.
        unsafe { std::env::set_var("JWT_KEY", "test-jwt-key-test-jwt-key-test-jwt-key") };
        let rcm = utils::get_redis_connection_manager()
            .await
            .expect("integration tests need DATABASE_HOST/DATABASE_PASSWORD of a running Valkey");
        app(
            rcm,
            vec![HeaderValue::from_static(ORIGIN)],
            ClientIpSource::RightmostXForwardedFor,
        )
    }

    /// A distinct client IP per call, so rate limits of different tests don't interfere.
    fn unique_ip() -> String {
        static NEXT: AtomicU32 = AtomicU32::new(1);
        let n = NEXT.fetch_add(1, Ordering::Relaxed) + std::process::id() * 1000;
        format!("10.{}.{}.{}", (n >> 16) & 255, (n >> 8) & 255, n & 255)
    }

    struct Res {
        status: StatusCode,
        headers: HeaderMap,
        body: Value,
    }

    async fn call(app: &Router, method: &str, uri: &str, ip: &str, auth: Option<&str>, body: Option<Value>) -> Res {
        let mut req = Request::builder()
            .method(method)
            .uri(uri)
            .header("x-forwarded-for", ip)
            .header("origin", ORIGIN);
        if let Some(auth) = auth {
            req = req.header("authorization", auth);
        }
        let req = match body {
            Some(body) => req
                .header("content-type", "application/json")
                .body(Body::from(body.to_string())),
            None => req.body(Body::empty()),
        }
        .unwrap();

        let res = app.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let headers = res.headers().clone();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        Res { status, headers, body }
    }

    fn bearer(jwt: &Value) -> String {
        format!("Bearer {}", jwt.as_str().unwrap())
    }

    /// Creates a session and returns (sessionId, host JWT, access code, sessionName).
    async fn create(app: &Router) -> (String, String, String, String) {
        let res = call(app, "POST", "/session", &unique_ip(), None, None).await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
        let r = &res.body["response"];
        (
            r["sessionId"].as_str().unwrap().to_string(),
            bearer(&r["jwt"]),
            r["accessCode"].as_str().unwrap().to_string(),
            r["sessionName"].as_str().unwrap().to_string(),
        )
    }

    #[tokio::test]
    #[ignore]
    async fn code_is_stable_and_guest_can_join() {
        let app = test_app().await;
        let (id, host, code, name) = create(&app).await;

        // GET /session is read-only: the code doesn't change between calls (S-1).
        for _ in 0..2 {
            let res = call(&app, "GET", "/session", &unique_ip(), Some(&host), None).await;
            assert_eq!(res.status, StatusCode::OK);
            assert_eq!(res.body["response"]["accessCode"], code.as_str());
            assert_eq!(res.body["response"]["sessionName"], name.as_str());
        }

        // Session names match case-insensitively.
        let res = call(&app, "GET", &format!("/idForName/{}", name.to_uppercase()), &unique_ip(), None, None).await;
        assert_eq!(res.body["response"]["sessionId"], id.as_str());

        let spaced = format!("{} {}", &code[..3], &code[3..]);
        let res = call(&app, "GET", &format!("/access/{id}"), &unique_ip(), Some(&spaced), None).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        let guest = bearer(&res.body["response"]["jwt"]);

        let res = call(&app, "GET", &format!("/files/{id}"), &unique_ip(), Some(&guest), None).await;
        assert_eq!(res.status, StatusCode::OK);

        // Guests can't act as host.
        let res = call(&app, "POST", &format!("/session/{id}/code"), &unique_ip(), Some(&guest), None).await;
        assert_eq!(res.status, StatusCode::UNAUTHORIZED);

        // Keep-alive renews the JWT (A-6) and keeps the session (S-2).
        let res = call(&app, "POST", &format!("/session/{id}/keepalive"), &unique_ip(), Some(&guest), None).await;
        assert_eq!(res.status, StatusCode::OK);
        assert!(res.body["response"]["jwt"].is_string());
    }

    #[tokio::test]
    #[ignore]
    async fn host_can_rotate_code() {
        let app = test_app().await;
        let (id, host, code, _) = create(&app).await;

        let res = call(&app, "POST", &format!("/session/{id}/code"), &unique_ip(), Some(&host), None).await;
        assert_eq!(res.status, StatusCode::OK);
        let new_code = res.body["response"]["accessCode"].as_str().unwrap().to_string();

        if new_code != code {
            let res = call(&app, "GET", &format!("/access/{id}"), &unique_ip(), Some(&code), None).await;
            assert_eq!(res.status, StatusCode::UNAUTHORIZED, "old code must stop working");
        }
        let res = call(&app, "GET", &format!("/access/{id}"), &unique_ip(), Some(&new_code), None).await;
        assert_eq!(res.status, StatusCode::OK);
    }

    #[tokio::test]
    #[ignore]
    async fn wrong_codes_are_limited_per_ip_and_per_session() {
        let app = test_app().await;
        let (id, host, code, _) = create(&app).await;
        let wrong = if code == "000000" { "000001" } else { "000000" };

        // Per IP: after 5 wrong codes the IP must wait, even with the right code.
        let ip = unique_ip();
        for _ in 0..WRONG_CODES_PER_IP {
            let res = call(&app, "GET", &format!("/access/{id}"), &ip, Some(wrong), None).await;
            assert_eq!(res.status, StatusCode::UNAUTHORIZED);
        }
        let res = call(&app, "GET", &format!("/access/{id}"), &ip, Some(&code), None).await;
        assert_eq!(res.status, StatusCode::TOO_MANY_REQUESTS);
        assert!(res.headers.contains_key(header::RETRY_AFTER));

        // Per session (SEC-12): wrong codes from many IPs replace the code.
        for _ in WRONG_CODES_PER_IP..WRONG_CODES_PER_SESSION {
            let res = call(&app, "GET", &format!("/access/{id}"), &unique_ip(), Some(wrong), None).await;
            assert_eq!(res.status, StatusCode::UNAUTHORIZED);
        }
        let res = call(&app, "GET", "/session", &unique_ip(), Some(&host), None).await;
        assert_eq!(res.body["response"]["forcedCodeRotations"], 1);
        let new_code = res.body["response"]["accessCode"].as_str().unwrap();
        if new_code != code {
            let res = call(&app, "GET", &format!("/access/{id}"), &unique_ip(), Some(&code), None).await;
            assert_eq!(res.status, StatusCode::UNAUTHORIZED);
        }
    }

    #[tokio::test]
    #[ignore]
    async fn sessions_are_rate_limited_per_ip_not_limited_to_one() {
        let app = test_app().await;
        let ip = unique_ip();
        for _ in 0..SESSIONS_PER_IP {
            let res = call(&app, "POST", "/session", &ip, None, None).await;
            assert_eq!(res.status, StatusCode::CREATED);
        }
        let res = call(&app, "POST", "/session", &ip, None, None).await;
        assert_eq!(res.status, StatusCode::TOO_MANY_REQUESTS);
        assert!(res.headers.contains_key(header::RETRY_AFTER));

        // A different client IP (real IP from X-Forwarded-For, SEC-1) is not affected.
        let res = call(&app, "POST", "/session", &unique_ip(), None, None).await;
        assert_eq!(res.status, StatusCode::CREATED);
    }

    #[tokio::test]
    #[ignore]
    async fn rename_validates_and_refuses_names_in_use() {
        let app = test_app().await;
        let (id_a, host_a, _, _) = create(&app).await;
        let (_, _, _, name_b) = create(&app).await;
        let rename = |name: &str| json!({ "name": name });

        let res = call(&app, "PUT", &format!("/session/{id_a}"), &unique_ip(), Some(&host_a), Some(rename("a/b"))).await;
        assert_eq!(res.status, StatusCode::BAD_REQUEST);

        let res = call(&app, "PUT", &format!("/session/{id_a}"), &unique_ip(), Some(&host_a), Some(rename(&name_b.to_lowercase()))).await;
        assert_eq!(res.status, StatusCode::CONFLICT);

        let new_name = format!("Test {}", &id_a[..8]);
        let res = call(&app, "PUT", &format!("/session/{id_a}"), &unique_ip(), Some(&host_a), Some(rename(&format!("  {new_name} ")))).await;
        assert_eq!(res.status, StatusCode::OK);
        assert_eq!(res.body["response"]["sessionName"], new_name.as_str());

        let res = call(&app, "GET", &format!("/idForName/{}", new_name.replace(' ', "%20")), &unique_ip(), None, None).await;
        assert_eq!(res.body["response"]["sessionId"], id_a.as_str());
    }

    #[tokio::test]
    #[ignore]
    async fn delete_removes_all_session_keys() {
        let app = test_app().await;
        let (id, host, code, name) = create(&app).await;

        let res = call(&app, "GET", &format!("/access/{id}"), &unique_ip(), Some(&code), None).await;
        let guest = bearer(&res.body["response"]["jwt"]);
        let files = json!([{ "name": "a.txt", "size": 3 }]);
        let res = call(&app, "POST", &format!("/files/{id}"), &unique_ip(), Some(&guest), Some(files)).await;
        assert_eq!(res.status, StatusCode::OK);
        call(&app, "GET", &format!("/access/{id}"), &unique_ip(), Some("999999x"), None).await;

        let res = call(&app, "DELETE", &format!("/session/{id}"), &unique_ip(), Some(&host), None).await;
        assert_eq!(res.status, StatusCode::OK);

        let rcm = utils::get_redis_connection_manager().await.unwrap();
        let left = utils::redis_handler::scan_keys(State(rcm.clone()), &format!("*{id}*")).await.unwrap();
        assert!(left.is_empty(), "keys left behind: {left:?}");
        assert!(!utils::redis_handler::exists(State(rcm), &utils::name_key(&name)).await.unwrap());
    }

    #[tokio::test]
    #[ignore]
    async fn cors_only_allows_the_configured_origin() {
        let app = test_app().await;
        let preflight = |origin: &'static str| {
            Request::builder()
                .method("OPTIONS")
                .uri("/session")
                .header("origin", origin)
                .header("access-control-request-method", "POST")
                .body(Body::empty())
                .unwrap()
        };
        let res = app.clone().oneshot(preflight(ORIGIN)).await.unwrap();
        assert_eq!(res.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN], ORIGIN);
        let res = app.oneshot(preflight("https://evil.example")).await.unwrap();
        assert!(!res.headers().contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN));
    }
}