pub mod redis_handler;

use axum::{
    extract::State,
    http::{header, HeaderMap, HeaderValue, Method, StatusCode},
};
use axum_client_ip::ClientIp;
use tower_http::cors::CorsLayer;
use rand::seq::IndexedRandom;
use redis::aio::ConnectionManager;

use log::error;

use serde::{Deserialize, Serialize};
use serde_json::json;

use std::time::{SystemTime, UNIX_EPOCH};

use rand::RngExt;
use sha256::digest;

use uuid::Uuid;

use jsonwebtoken::{self, EncodingKey};

pub async fn get_redis_connection_manager(
) -> Result<redis::aio::ConnectionManager, redis::RedisError> {
    let database_password = std::env::var("DATABASE_PASSWORD").unwrap_or_default();
    let database_host = std::env::var("DATABASE_HOST").unwrap_or_else(|_| "database".to_string());
    let database_port = std::env::var("DATABASE_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(6379);

    // Built without a URL so passwords containing URL-reserved characters work.
    let mut redis_settings = redis::RedisConnectionInfo::default();
    if !database_password.is_empty() {
        redis_settings = redis_settings.set_password(database_password);
    }
    let connection_info = redis::IntoConnectionInfo::into_connection_info(
        redis::ConnectionAddr::Tcp(database_host, database_port),
    )?
    .set_redis_settings(redis_settings);
    let client = redis::Client::open(connection_info)?;

    let config = redis::aio::ConnectionManagerConfig::new();

    let redis_connection_manager = match ConnectionManager::new_with_config(client, config).await {
        Ok(m) => m,
        Err(e) => {
            error!("Error connecting to Redis: {}", e);
            return Err(e);
        }
    };

    Ok(redis_connection_manager)
}

/// Web origins allowed to call the API/transmittor, from the comma-separated `CORS_ORIGIN` env var
/// (e.g. `https://drag-n-share.com`).
pub fn allowed_origins() -> Vec<HeaderValue> {
    let raw = std::env::var("CORS_ORIGIN")
        .expect("CORS_ORIGIN must be set to the web origin(s), comma-separated");
    parse_origins(&raw).unwrap_or_else(|e| panic!("Invalid CORS_ORIGIN: {e}"))
}

fn parse_origins(raw: &str) -> Result<Vec<HeaderValue>, String> {
    let origins = raw
        .split(',')
        .map(str::trim)
        .filter(|origin| !origin.is_empty())
        .map(|origin| {
            if origin == "*" || origin.ends_with('/') || !origin.contains("://") {
                return Err(format!("'{origin}' is not an origin like https://example.com"));
            }
            origin.parse().map_err(|_| format!("'{origin}' is not a valid header value"))
        })
        .collect::<Result<Vec<HeaderValue>, String>>()?;
    if origins.is_empty() {
        return Err("no origin given".to_string());
    }
    Ok(origins)
}

pub fn cors_layer(origins: Vec<HeaderValue>) -> CorsLayer {
    CorsLayer::new()
        .allow_origin(origins)
        .allow_methods([Method::GET, Method::POST, Method::PUT, Method::DELETE])
        .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE])
}

const CALL_RATE_LIMIT_SEC: i64 = 1;

pub async fn handle_call_rate_limit(
    rcm: State<ConnectionManager>,
    ref ip: &ClientIp,
) -> Result<(), (StatusCode, String)> {
    let ip = ip.0.to_string();

    if redis_handler::sismember(rcm.clone(), "calls", &ip).await? {
        return Err((
            StatusCode::TOO_MANY_REQUESTS,
            json!({
                "success": false,
                "message": "rate limit exceeded"
            })
            .to_string(),
        ));
    }

    redis_handler::sadd(rcm.clone(), "calls", &ip, Some(CALL_RATE_LIMIT_SEC)).await?;

    Ok(())
}

pub async fn check_session_exists(
    rcm: State<ConnectionManager>,
    ref session_id: &str,
) -> Result<(), (StatusCode, String)> {
    let key = format!("session:{}", session_id);

    if !redis_handler::exists(rcm.clone(), &key).await? {
        return Err((
            StatusCode::NOT_FOUND,
            json!({
                "success": false,
                "message": "session id not found"
            })
            .to_string(),
        ));
    }

    Ok(())
}

pub async fn get_random_dragon_name(
    rcm: State<ConnectionManager>,
) -> Result<String, (StatusCode, String)> {
    let dragon_names = vec![
        "Smaug",
        "Drogon",
        "Slifer",
        "Tiamat",
        "Toothless",
        "Drake",
        "Dragonite",
        "Viserion",
        "Draco",
        "Falkor",
        "Saphira",
        "Mushu",
        "Diaval",
        "Haku",
        "Rhaegal",
        "Balerion",
        "Meraxes",
        "Syrax",
        "Shenron",
        "Ran",
        "Shaw",
    ];

    // first random name
    let dragon_name = dragon_names
        .choose(&mut rand::rng())
        .unwrap_or(&dragon_names[0])
        .to_string();
    let key = format!("session:{}", dragon_name);

    if !redis_handler::exists(rcm.clone(), &key).await? {
        return Ok(dragon_name);
    }

    // any name from list
    for name in dragon_names {
        let key = format!("session:{}", name);
        if !redis_handler::exists(rcm.clone(), &key).await? {
            return Ok(name.to_string());
        }
    }

    // first random name with counter
    let mut counter = 1;
    loop {
        let nr_key = format!("session:{}{}", &dragon_name, counter);

        if !redis_handler::exists(rcm.clone(), &nr_key).await? {
            return Ok(format!("{}{}", &dragon_name, counter));
        }

        counter += 1;
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Claims {
    pub aud: String,
    pub sub: String,
    pub iat: u128,
    pub exp: u128,
    pub is_host: bool,
}

pub fn create_jwt(
    ref session_id: &str,
    ref user_id: Option<&str>,
) -> Result<String, (StatusCode, String)> {
    let jwt_key = std::env::var("JWT_KEY").unwrap_or_default();

    let key = EncodingKey::from_secret(jwt_key.as_ref()).map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({
                "success": false,
                "response": "invalid jwt key"
            })
            .to_string(),
        )
    })?;
    let header = jsonwebtoken::Header::new(jsonwebtoken::Algorithm::HS256);
    let claims = Claims {
        aud: session_id.to_string(),
        sub: user_id.unwrap_or(&get_uuid()).to_string(),
        iat: get_current_timestamp(),
        exp: get_current_timestamp() + JWT_EXPIRATION_TIME,
        is_host: !user_id.is_none(),
    };

    match jsonwebtoken::encode(&header, &claims, &key) {
        Ok(token) => Ok(token),
        Err(_) => {
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({
                    "success": false,
                    "response": "failed to create jwt"
                })
                .to_string(),
            ))
        }
    }
}

const JWT_EXPIRATION_TIME: u128 = 60 * 60 * 1000; // 1 hour

pub fn decode_jwt(ref jwt: &str) -> Result<Claims, (StatusCode, String)> {
    let jwt_key = std::env::var("JWT_KEY").map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({
                "success": false,
                "response": "failed to locate jwt key"
            })
            .to_string(),
        )
    })?;

    let mut validation = jsonwebtoken::Validation::new(jsonwebtoken::Algorithm::HS256);
    validation.validate_aud = false;

    let key = jsonwebtoken::DecodingKey::from_secret(jwt_key.as_ref()).map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({
                "success": false,
                "response": "invalid jwt key"
            })
            .to_string(),
        )
    })?;

    let decoded_jwt = match jsonwebtoken::decode::<Claims>(&jwt, &key, &validation) {
        Ok(v) => v,
        Err(e) => {
            error!("decode_jwt: {:?}", e);

            return Err((
                StatusCode::UNAUTHORIZED,
                json!({
                    "success": false,
                    "response": "failed to decode jwt"
                })
                .to_string(),
            ));
        }
    };

    let claims = decoded_jwt.claims;
    let now = get_current_timestamp();

    if (now - claims.iat) > JWT_EXPIRATION_TIME {
        return Err((
            StatusCode::UNAUTHORIZED,
            json!({
                "success": false,
                "response": "jwt expired"
            })
            .to_string(),
        ));
    }

    Ok(claims)
}

pub fn decode_jwt_from_header(ref headers: &HeaderMap) -> Result<Claims, (StatusCode, String)> {
    let auth = get_header(&headers, "authorization")?;
    let parts = auth.split(" ");
    let jwt = parts.last().unwrap_or("");
    let claims = decode_jwt(&jwt)?;

    Ok(claims)
}

pub fn get_hash_value(hash_vec: &Vec<String>, key: &str) -> Option<String> {
    let key_idx = hash_vec.iter().position(|x| x == key);
    if key_idx.is_none() {
        return None;
    }

    hash_vec.get(key_idx.unwrap() + 1).map(|x| x.to_string())
}

pub fn check_user_is_host(
    ref headers: &HeaderMap,
    session_id: &str,
) -> Result<(), (StatusCode, String)> {
    let auth = get_header(&headers, "authorization")?;
    let parts = auth.split(" ");
    let jwt = parts.last().unwrap_or("");

    let claims = decode_jwt(&jwt)?;

    if claims.aud != session_id {
        return Err((
            StatusCode::UNAUTHORIZED,
            json!({
                "success": false,
                "message": "invalid session id"
            })
            .to_string(),
        ));
    }

    if !claims.is_host {
        return Err((
            StatusCode::UNAUTHORIZED,
            json!({
                "success": false,
                "message": "permission denied"
            })
            .to_string(),
        ));
    }

    Ok(())
}

pub fn get_current_timestamp() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis()
}

pub struct User {
    pub id: String,
    pub is_host: bool,
}

pub fn check_user_is_in_session(
    ref headers: &HeaderMap,
    session_id: &str,
) -> Result<User, (StatusCode, String)> {
    let auth = get_header(&headers, "authorization")?;
    let parts = auth.split(" ");
    let jwt = parts.last().unwrap_or("");
    let claims = decode_jwt(&jwt)?;

    if claims.aud != session_id {
        return Err((
            StatusCode::UNAUTHORIZED,
            json!({
                "success": false,
                "message": "invalid session id"
            })
            .to_string(),
        ));
    }

    Ok(User {
        id: claims.sub,
        is_host: claims.is_host,
    })
}

pub fn get_header(ref headers: &HeaderMap, key: &str) -> Result<String, (StatusCode, String)> {
    let header = headers.get("Authorization");
    if header.is_none() {
        return Err((
            StatusCode::BAD_REQUEST,
            json!({
                "success": false,
                "message": format!("{} header not found", key)
            })
            .to_string(),
        ));
    }

    let header = header.unwrap().to_str().unwrap();
    Ok(header.to_string())
}

pub fn get_random_six_digit_code() -> String {
    let code = rand::rng().random_range(1..999999);
    let code_str = format!("{:06}", code);

    code_str
}

pub fn sha256(s: &str) -> String {
    digest(s)
}

pub fn get_uuid() -> String {
    Uuid::new_v4().to_string()
}

pub fn deserialize_data<T: serde::de::DeserializeOwned>(
    data: &String,
) -> Result<T, (StatusCode, String)> {
    match serde_json::from_str::<T>(&data) {
        Ok(data) => Ok(data),
        Err(_) => Err((StatusCode::BAD_REQUEST, "Wrong data format.".to_string())),
    }
}

pub async fn check_user_is_in_file_request(
    rcm: State<ConnectionManager>,
    request_id: &String,
    user_id: &String,
) -> Result<(), (StatusCode, String)> {
    let key = format!("file.req.users:{}", &request_id);
    redis_handler::sismember(rcm, &key, &user_id)
        .await
        .map_err(|_| {
            (
                StatusCode::UNAUTHORIZED,
                "User not in file request.".to_string(),
            )
        })?;

    Ok(())
}

pub async fn get_user_files(
    rcm: State<ConnectionManager>,
    session_id: &String,
    user_id: &String,
) -> Result<Vec<String>, String> {
    let key = format!("files:{}", &session_id);
    let files = match redis_handler::smembers(rcm.clone(), &key).await {
        Ok(files) => Some(files),
        Err(_) => None,
    };

    if files.is_none() {
        return Ok(Vec::new());
    }

    let files = files.unwrap();

    let mut user_files: Vec<String> = Vec::new();
    for file in files {
        let key = format!("files:{}:{}", &session_id, &file);
        let owner_id = match redis_handler::hget(rcm.clone(), &key, "owner.id").await {
            Ok(owner_id) => Some(owner_id),
            Err(_) => None,
        };

        if owner_id.is_none() {
            continue;
        }
        let owner_id = owner_id.unwrap();

        if &owner_id == user_id {
            user_files.push(file);
        }
    }

    Ok(user_files)
}

pub async fn is_request_ready(rcm: State<ConnectionManager>, request_id: &String) -> bool {
    let key = format!("file.req.ready:{}", &request_id);
    let is_ready = match redis_handler::exists(rcm.clone(), &key).await {
        Ok(exists) => exists,
        Err(_) => {
            error!("Failed to check if file request is ready: {}", &request_id);
            false
        }
    };

    is_ready
}

pub async fn prolong_session(rcm: State<ConnectionManager>, session_id: &String) {
    let key = format!("session:{}", &session_id);
    let session_name = match redis_handler::hget(rcm.clone(), &key, "name").await {
        Ok(session_name) => Some(session_name),
        Err(_) => None,
    };

    if session_name.is_none() {
        return;
    }

    let session_name = session_name.unwrap();

    match redis_handler::expire(rcm.clone(), &key, None).await {
        Ok(_) => (),
        Err(_) => {
            error!("Failed to prolong session: {}", &key);
        }
    }

    let key = format!("session:{}", &session_name);
    match redis_handler::expire(rcm.clone(), &key, None).await {
        Ok(_) => (),
        Err(_) => {
            error!("Failed to prolong session: {}", &session_name);
        }
    }

    let key = format!("files:{}", &session_id);
    let files = match redis_handler::smembers(rcm.clone(), &key).await {
        Ok(files) => files,
        Err(_) => Vec::new(),
    };

    match redis_handler::expire(rcm.clone(), &key, None).await {
        Ok(_) => (),
        Err(_) => {
            error!("Failed to prolong session files: {}", &session_id);
        }
    }

    for file in files {
        let key = format!("files:{}:{}", &session_id, &file);
        match redis_handler::expire(rcm.clone(), &key, None).await {
            Ok(_) => (),
            Err(_) => {
                error!("Failed to prolong file: {}", &key);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::parse_origins;

    #[test]
    fn parses_comma_separated_origins() {
        let origins = parse_origins(" https://a.example , http://localhost ,").unwrap();
        assert_eq!(origins, ["https://a.example", "http://localhost"]);
    }

    #[test]
    fn rejects_wildcards_paths_and_empty_values() {
        assert!(parse_origins("*").is_err());
        assert!(parse_origins("https://a.example/").is_err());
        assert!(parse_origins("a.example").is_err());
        assert!(parse_origins(" , ").is_err());
    }
}