use axum::{extract::State, http::StatusCode};

use redis::{aio::ConnectionManager, AsyncCommands};

use log::error;
use serde_json::json;

const EXPIRATION_TIME: i64 = 300; // 5min
const DB_ERROR_MSG: &str = "error connection to database";

pub async fn expire(
    mut rcm: State<ConnectionManager>,
    ref key: &str,
    seconds: Option<i64>,
) -> Result<(), (StatusCode, String)> {
    let mut exp_time = EXPIRATION_TIME;

    if seconds.is_some() {
        exp_time = seconds.unwrap();
    }

    match rcm.expire::<&str, i64>(&key, exp_time).await {
        Ok(_) => Ok(()),
        Err(e) => {
            error!("expire: {:?}", e);

            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({
                    "success": false,
                    "message": DB_ERROR_MSG
                })
                .to_string(),
            ));
        }
    }
}

pub async fn exists(
    mut rcm: State<ConnectionManager>,
    ref key: &str,
) -> Result<bool, (StatusCode, String)> {
    match rcm.exists(&key).await {
        Ok(v) => Ok(v),
        Err(e) => {
            error!("exists: {:?}", e);

            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({
                    "success": false,
                    "message": DB_ERROR_MSG
                })
                .to_string(),
            ));
        }
    }
}

pub async fn set(
    mut rcm: State<ConnectionManager>,
    ref key: &str,
    ref val: &str,
    expiration_time: Option<i64>,
) -> Result<(), (StatusCode, String)> {
    let expiration_time = expiration_time.unwrap_or(EXPIRATION_TIME) as u64;

    match rcm
        .set_ex::<&str, &str, bool>(&key, &val, expiration_time)
        .await
    {
        Ok(_) => Ok(()),
        Err(e) => {
            error!("set: {:?}", e);

            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({
                    "success": false,
                    "message": DB_ERROR_MSG
                })
                .to_string(),
            ));
        }
    }
}

pub async fn incr(
    mut rcm: State<ConnectionManager>,
    ref key: &str,
    expiration_time: Option<i64>,
) -> Result<i64, (StatusCode, String)> {
    match rcm.incr(&key, 1).await {
        Ok(amount) => {
            expire(rcm, &key, expiration_time).await?;

            return Ok(amount);
        }
        Err(e) => {
            error!("incr: {:?}", e);

            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({
                    "success": false,
                    "message": DB_ERROR_MSG
                })
                .to_string(),
            ));
        }
    }
}

pub async fn del(
    mut rcm: State<ConnectionManager>,
    ref key: &str,
) -> Result<(), (StatusCode, String)> {
    match rcm.del::<&str, String>(&key).await {
        Ok(_) => Ok(()),
        Err(e) => {
            error!("del: {:?}", e);

            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({
                    "success": false,
                    "message": DB_ERROR_MSG
                })
                .to_string(),
            ));
        }
    }
}

pub async fn get(
    mut rcm: State<ConnectionManager>,
    ref key: &str,
) -> Result<String, (StatusCode, String)> {
    if !exists(rcm.clone(), &key).await? {
        return Ok("".to_string());
    }

    match rcm.get(&key).await {
        Ok(v) => Ok(v),
        Err(e) => {
            error!("get: {:?}", e);

            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({
                    "success": false,
                    "message": DB_ERROR_MSG
                })
                .to_string(),
            ));
        }
    }
}

pub async fn sadd(
    mut rcm: State<ConnectionManager>,
    ref key: &str,
    ref val: &str,
    expiration_time: Option<i64>,
) -> Result<(), (StatusCode, String)> {
    match rcm.sadd::<&str, &str, String>(&key, &val).await {
        Ok(_) => {
            expire(rcm, &key, expiration_time).await?;
            return Ok(());
        }
        Err(e) => {
            error!("sadd: {:?}", e);

            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({
                    "success": false,
                    "message": DB_ERROR_MSG
                })
                .to_string(),
            ));
        }
    }
}

pub async fn sismember(
    mut rcm: State<ConnectionManager>,
    ref key: &str,
    ref val: &str,
) -> Result<bool, (StatusCode, String)> {
    match rcm.sismember(&key, &val).await {
        Ok(v) => Ok(v),
        Err(e) => {
            error!("sismember: {:?}", e);

            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({
                    "success": false,
                    "message": DB_ERROR_MSG
                })
                .to_string(),
            ));
        }
    }
}

pub async fn smembers(
    mut rcm: State<ConnectionManager>,
    ref key: &str,
) -> Result<Vec<String>, (StatusCode, String)> {
    match rcm.smembers(&key).await {
        Ok(v) => Ok(v),
        Err(e) => {
            error!("smembers: {:?}", e);

            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({
                    "success": false,
                    "message": DB_ERROR_MSG
                })
                .to_string(),
            ));
        }
    }
}

pub async fn srem(
    mut rcm: State<ConnectionManager>,
    ref key: &str,
    ref val: &str,
) -> Result<String, (StatusCode, String)> {
    match rcm.srem(&key, &val).await {
        Ok(v) => Ok(v),
        Err(e) => {
            error!("srem: {:?}", e);

            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({
                    "success": false,
                    "message": DB_ERROR_MSG
                })
                .to_string(),
            ));
        }
    }
}

pub async fn hset_multiple(
    mut rcm: State<ConnectionManager>,
    ref key: &str,
    ref items: &[(&str, &str)],
    expiration_time: Option<i64>,
) -> Result<(), (StatusCode, String)> {
    match rcm
        .hset_multiple::<&str, &str, &str, String>(&key, &items)
        .await
    {
        Ok(_) => {
            expire(rcm, &key, expiration_time).await?;

            return Ok(());
        }
        Err(e) => {
            error!("hset_multiple: {:?}", e);

            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({
                    "success": false,
                    "message": DB_ERROR_MSG
                })
                .to_string(),
            ));
        }
    }
}

pub async fn hget(
    mut rcm: State<ConnectionManager>,
    ref key: &str,
    ref field: &str,
) -> Result<String, (StatusCode, String)> {
    match rcm.hget(&key, &field).await {
        Ok(v) => Ok(v),
        Err(e) => {
            error!("hget: {:?}", e);

            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({
                    "success": false,
                    "message": DB_ERROR_MSG
                })
                .to_string(),
            ));
        }
    }
}

pub async fn hgetall(
    mut rcm: State<ConnectionManager>,
    ref key: &str,
) -> Result<Vec<String>, (StatusCode, String)> {
    match rcm.hgetall(&key).await {
        Ok(v) => Ok(v),
        Err(e) => {
            error!("hgetall: {:?}", e);

            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({
                    "success": false,
                    "message": DB_ERROR_MSG
                })
                .to_string(),
            ));
        }
    }
}

pub async fn lpush(
    mut rcm: State<ConnectionManager>,
    ref key: &str,
    ref val: &str,
    expiration_time: Option<i64>,
) -> Result<(), (StatusCode, String)> {
    match rcm.lpush::<&str, &str, String>(&key, &val).await {
        Ok(_) => {
            expire(rcm, &key, expiration_time).await?;

            return Ok(());
        },
        Err(e) => {
            error!("lpush: {:?}", e);

            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({
                    "success": false,
                    "message": DB_ERROR_MSG
                })
                .to_string(),
            ));
        }
    }
}

pub async fn lpop(
    mut rcm: State<ConnectionManager>,
    ref key: &str,
) -> Result<String, (StatusCode, String)> {
    match rcm.lpop(&key, None).await {
        Ok(v) => Ok(v),
        Err(e) => {
            error!("lpop: {:?}", e);

            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({
                    "success": false,
                    "message": DB_ERROR_MSG
                })
                .to_string(),
            ));
        }
    }
}

pub async fn rpop(
    mut rcm: State<ConnectionManager>,
    ref key: &str,
) -> Result<String, (StatusCode, String)> {
    match rcm.rpop(&key, None).await {
        Ok(v) => Ok(v),
        Err(e) => {
            error!("rpop: {:?}", e);

            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({
                    "success": false,
                    "message": DB_ERROR_MSG
                })
                .to_string(),
            ));
        }
    }
}

pub async fn llen(
    mut rcm: State<ConnectionManager>,
    ref key: &str,
) -> Result<i64, (StatusCode, String)> {
    match rcm.llen(&key).await {
        Ok(v) => Ok(v),
        Err(e) => {
            error!("llen: {:?}", e);

            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({
                    "success": false,
                    "message": DB_ERROR_MSG
                })
                .to_string(),
            ));
        }
    }
}

fn db_error(context: &str, e: redis::RedisError) -> (StatusCode, String) {
    error!("{}: {:?}", context, e);
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        json!({
            "success": false,
            "message": DB_ERROR_MSG
        })
        .to_string(),
    )
}

/// `SET key val NX EX ttl`. Returns false if the key already exists.
pub async fn set_nx(
    mut rcm: State<ConnectionManager>,
    key: &str,
    val: &str,
    expiration_time: Option<i64>,
) -> Result<bool, (StatusCode, String)> {
    let reply: Option<String> = redis::cmd("SET")
        .arg(key)
        .arg(val)
        .arg("NX")
        .arg("EX")
        .arg(expiration_time.unwrap_or(EXPIRATION_TIME))
        .query_async(&mut *rcm)
        .await
        .map_err(|e| db_error("set_nx", e))?;
    Ok(reply.is_some())
}

/// Fixed-window counter: increments `key` and starts its expiry only on the first hit,
/// so further hits don't extend the window. Returns the new count.
pub async fn incr_window(
    mut rcm: State<ConnectionManager>,
    key: &str,
    window_seconds: i64,
) -> Result<i64, (StatusCode, String)> {
    let (count, _): (i64, bool) = redis::pipe()
        .atomic()
        .incr(key, 1)
        .cmd("EXPIRE")
        .arg(key)
        .arg(window_seconds)
        .arg("NX")
        .query_async(&mut *rcm)
        .await
        .map_err(|e| db_error("incr_window", e))?;
    Ok(count)
}

/// Remaining time to live in seconds (negative if the key has no expiry or doesn't exist).
pub async fn ttl(mut rcm: State<ConnectionManager>, key: &str) -> Result<i64, (StatusCode, String)> {
    rcm.ttl(key).await.map_err(|e| db_error("ttl", e))
}

/// All keys matching a glob pattern (uses SCAN, so it doesn't block the database).
pub async fn scan_keys(
    mut rcm: State<ConnectionManager>,
    pattern: &str,
) -> Result<Vec<String>, (StatusCode, String)> {
    let mut keys = Vec::new();
    let mut cursor: u64 = 0;
    loop {
        let (next, batch): (u64, Vec<String>) = redis::cmd("SCAN")
            .arg(cursor)
            .arg("MATCH")
            .arg(pattern)
            .arg("COUNT")
            .arg(1000)
            .query_async(&mut *rcm)
            .await
            .map_err(|e| db_error("scan_keys", e))?;
        keys.extend(batch);
        if next == 0 {
            return Ok(keys);
        }
        cursor = next;
    }
}

pub async fn del_many(
    mut rcm: State<ConnectionManager>,
    keys: &[String],
) -> Result<(), (StatusCode, String)> {
    if keys.is_empty() {
        return Ok(());
    }
    rcm.del::<_, i64>(keys)
        .await
        .map(|_| ())
        .map_err(|e| db_error("del_many", e))
}
pub async fn hincr(
    mut rcm: State<ConnectionManager>,
    key: &str,
    field: &str,
) -> Result<i64, (StatusCode, String)> {
    rcm.hincr(key, field, 1)
        .await
        .map_err(|e| db_error("hincr", e))
}