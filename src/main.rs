use reqwest::{Client, StatusCode};
use serde::Deserialize;
use std::{env, fmt, time::Duration};

const BASE_URL: &str = "https://api.infrai.cc";
const FLAG_KEY: &str = "game-backend-ab";

#[derive(Debug)]
pub enum InfraiError {
    Transport(reqwest::Error),
    Decode(serde_json::Error),
    Api { code: String, message: String, status: u16 },
    MissingKey,
}

impl fmt::Display for InfraiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Transport(e) => write!(f, "transport error: {e}"),
            Self::Decode(e) => write!(f, "invalid response envelope: {e}"),
            Self::Api { code, message, status } => write!(f, "Infrai {status} {code}: {message}"),
            Self::MissingKey => write!(f, "INFRAI_API_KEY is required"),
        }
    }
}
impl std::error::Error for InfraiError {}

#[derive(Debug, Deserialize)]
struct Envelope<T> {
    ok: bool,
    data: Option<T>,
    error: Option<ApiError>,
}
#[derive(Debug, Deserialize)]
struct ApiError { code: Option<String>, message: Option<String>, hint: Option<String> }

#[derive(Debug, Deserialize)]
struct FlagValue { value: serde_json::Value }

#[derive(Clone)]
struct Infrai { http: Client, key: String }

impl Infrai {
    fn from_env() -> Result<Self, InfraiError> {
        Ok(Self { http: Client::new(), key: env::var("INFRAI_API_KEY").map_err(|_| InfraiError::MissingKey)? })
    }

    async fn get_json<T: for<'de> Deserialize<'de>>(&self, path: &str) -> Result<T, InfraiError> {
        let mut delay = Duration::from_millis(200);
        for attempt in 0..4 {
            let response = self.http.request(reqwest::Method::GET, format!("{BASE_URL}{path}")).header("Authorization", format!("Bearer {}", self.key)).send().await.map_err(InfraiError::Transport)?;
            let status = response.status();
            let retry_after = response.headers().get("retry-after").and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<u64>().ok());
            let bytes = response.bytes().await.map_err(InfraiError::Transport)?;
            let envelope: Envelope<T> = serde_json::from_slice(&bytes).map_err(InfraiError::Decode)?;
            if !envelope.ok {
                let e = envelope.error.unwrap_or(ApiError { code: None, message: None, hint: None });
                if status == StatusCode::TOO_MANY_REQUESTS && attempt < 3 {
                    tokio::time::sleep(Duration::from_secs(retry_after.unwrap_or(delay.as_secs().max(1)))).await;
                    delay *= 2;
                    continue;
                }
                return Err(InfraiError::Api { code: e.code.unwrap_or_else(|| "API_ERROR".into()), message: e.message.or(e.hint).unwrap_or_else(|| "request rejected".into()), status: status.as_u16() });
            }
            return envelope.data.ok_or_else(|| InfraiError::Api { code: "EMPTY_DATA".into(), message: "successful response had no data".into(), status: status.as_u16() });
        }
        unreachable!()
    }

    async fn bucket_for(&self, user_id: &str) -> Result<serde_json::Value, InfraiError> {
        // flags.get_value is the stable assignment read for this experiment key.
        let query = reqwest::Url::parse_with_params(
            BASE_URL,
            &[("user_id", user_id)],
        ).expect("valid base URL");
        let path = format!("/v1/flags/get_value/{FLAG_KEY}?{}", query.query().unwrap());
        let flag: FlagValue = self.get_json(path.as_str()).await?;
        Ok(flag.value)
    }

    async fn user_exists(&self, user_id: &str) -> Result<bool, InfraiError> {
        let _: serde_json::Value = self.get_json(&format!("/v1/auth/user/get/{user_id}")).await?;
        Ok(true)
    }
}

fn treatment(bucket: &serde_json::Value) -> &'static str { if bucket.as_str() == Some("variant") { "new-event-feed" } else { "control-event-feed" } }

#[tokio::main]
async fn main() -> Result<(), InfraiError> {
    let user_id = env::args().nth(1).unwrap_or_else(|| "player-42".into());
    let api = Infrai::from_env()?;
    let bucket = api.bucket_for(&user_id).await?;
    let _ = api.user_exists(&user_id).await?;
    println!("player={user_id} bucket={bucket} treatment={}", treatment(&bucket));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{treatment, Envelope, FlagValue};
    #[test]
    fn flag_response_selects_treatment_from_value() {
        let response: Envelope<FlagValue> = serde_json::from_str(
            r#"{"ok":true,"data":{"value":"variant"},"error":null}"#,
        ).unwrap();
        assert_eq!(treatment(&response.data.unwrap().value), "new-event-feed");
    }
    #[test]
    fn variant_bucket_selects_new_feed() { assert_eq!(treatment(&serde_json::json!("variant")), "new-event-feed"); assert_eq!(treatment(&serde_json::json!("control")), "control-event-feed"); }

    #[test]
    fn non_string_flag_values_select_control() {
        for value in [serde_json::json!(null), serde_json::json!(true), serde_json::json!(42), serde_json::json!(["variant"]), serde_json::json!({"bucket": "variant"})] {
            let response: Envelope<FlagValue> = serde_json::from_value(serde_json::json!({"ok": true, "data": {"value": value}, "error": null})).unwrap();
            assert_eq!(treatment(&response.data.unwrap().value), "control-event-feed");
        }
    }
}
