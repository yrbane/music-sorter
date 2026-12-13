use anyhow::{Context, Result, bail};
use std::path::Path;
use std::process::Command;
use std::sync::OnceLock;
use std::time::Duration;

use crate::rate_limiter::RateLimiter;

#[derive(Debug, Clone)]
pub struct FingerprintResult {
    pub duration: u32,
    pub fingerprint: String,
}

pub fn is_fpcalc_available() -> bool {
    Command::new("fpcalc").arg("-version").output().is_ok()
}

pub fn generate_fingerprint(path: &Path) -> Result<FingerprintResult> {
    let output = Command::new("fpcalc")
        .arg("-json")
        .arg(path.as_os_str())
        .output()
        .context("Impossible de lancer fpcalc")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("fpcalc a échoué : {}", stderr);
    }

    let json: serde_json::Value = serde_json::from_slice(&output.stdout)
        .context("Impossible de parser la sortie JSON de fpcalc")?;

    let duration = json["duration"]
        .as_f64()
        .map(|d| d as u32)
        .context("Durée manquante dans la sortie fpcalc")?;

    let fingerprint = json["fingerprint"]
        .as_str()
        .context("Fingerprint manquant dans la sortie fpcalc")?
        .to_string();

    Ok(FingerprintResult {
        duration,
        fingerprint,
    })
}

/// Génère un fingerprint avec cache : consulte d'abord le cache,
/// puis lance fpcalc et enregistre le résultat si miss.
pub fn generate_or_cached(cache: &crate::cache::Cache, path: &Path) -> Result<FingerprintResult> {
    let hash = crate::cache_keys::content_hash(path)?;
    if let Some((fingerprint, duration)) = cache.lookup_fingerprint(&hash)? {
        return Ok(FingerprintResult {
            fingerprint,
            duration: duration as u32,
        });
    }
    let fp = generate_fingerprint(path)?;
    cache.record_fingerprint(&hash, &fp.fingerprint, fp.duration as i64)?;
    Ok(fp)
}

/// Client HTTP partagé pour AcoustID (timeout, User-Agent, pool de connexions).
fn acoustid_client() -> &'static reqwest::blocking::Client {
    static CLIENT: OnceLock<reqwest::blocking::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::blocking::Client::builder()
            .user_agent(concat!(
                "music-sorter/",
                env!("CARGO_PKG_VERSION"),
                " (https://github.com/yrbane/music-sorter)"
            ))
            .timeout(Duration::from_secs(10))
            .gzip(true)
            .pool_max_idle_per_host(4)
            .build()
            .expect("Impossible de construire le client HTTP AcoustID")
    })
}

/// Limiteur de débit AcoustID (~3 req/s max selon les conditions de l'API).
fn acoustid_rate_limiter() -> &'static RateLimiter {
    static LIMITER: OnceLock<RateLimiter> = OnceLock::new();
    LIMITER.get_or_init(|| RateLimiter::new(Duration::from_millis(350)))
}

fn build_lookup_url(api_key: &str, fingerprint: &FingerprintResult) -> String {
    format!(
        "https://api.acoustid.org/v2/lookup?client={}&duration={}&fingerprint={}&meta=recordings",
        crate::retry::percent_encode(api_key),
        fingerprint.duration,
        crate::retry::percent_encode(&fingerprint.fingerprint)
    )
}

pub fn lookup_acoustid(api_key: &str, fingerprint: &FingerprintResult) -> Result<Option<String>> {
    let url = build_lookup_url(api_key, fingerprint);

    let client = acoustid_client();
    let response =
        match crate::retry::get_with_retry(Some(acoustid_rate_limiter()), || client.get(&url)) {
            Some(r) => r,
            None => return Ok(None),
        };

    let resp: serde_json::Value = response.json().context("Erreur parsing réponse AcoustID")?;

    let recording_id = parse_acoustid_response(&resp);
    Ok(recording_id)
}

/// Lookup AcoustID avec cache : renvoie le MBID d'enregistrement, en mémorisant
/// le résultat (y compris l'absence de match) pour éviter de refaire l'appel HTTP.
pub fn lookup_acoustid_cached(
    cache: &crate::cache::Cache,
    api_key: &str,
    fingerprint: &FingerprintResult,
    ttl_secs: i64,
) -> Result<Option<String>> {
    let key = crate::cache_keys::api_key(&format!(
        "{}:{}",
        fingerprint.duration, fingerprint.fingerprint
    ));
    if let Some(cached) = cache.lookup_api("acoustid", &key, ttl_secs)? {
        return Ok(if cached.is_empty() {
            None
        } else {
            Some(cached)
        });
    }
    let recording_id = lookup_acoustid(api_key, fingerprint)?;
    cache.record_api("acoustid", &key, recording_id.as_deref().unwrap_or(""))?;
    Ok(recording_id)
}

fn parse_acoustid_response(resp: &serde_json::Value) -> Option<String> {
    resp["results"]
        .as_array()?
        .iter()
        .filter(|r| r["score"].as_f64().unwrap_or(0.0) > 0.5)
        .filter_map(|r| r["recordings"].as_array())
        .flatten()
        .filter_map(|rec| rec["id"].as_str())
        .next()
        .map(|s| s.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_acoustid_response_with_match() {
        let json = serde_json::json!({
            "status": "ok",
            "results": [{"score": 0.95, "recordings": [{"id": "abc-123-def"}]}]
        });
        let result = parse_acoustid_response(&json);
        assert_eq!(result, Some("abc-123-def".into()));
    }

    #[test]
    fn test_parse_acoustid_response_low_score() {
        let json = serde_json::json!({
            "status": "ok",
            "results": [{"score": 0.2, "recordings": [{"id": "abc-123"}]}]
        });
        let result = parse_acoustid_response(&json);
        assert_eq!(result, None);
    }

    #[test]
    fn test_parse_acoustid_response_empty() {
        let json = serde_json::json!({"status": "ok", "results": []});
        let result = parse_acoustid_response(&json);
        assert_eq!(result, None);
    }

    #[test]
    fn test_parse_acoustid_response_no_recordings() {
        let json = serde_json::json!({"status": "ok", "results": [{"score": 0.9}]});
        let result = parse_acoustid_response(&json);
        assert_eq!(result, None);
    }

    #[test]
    fn test_build_lookup_url_encodes_params() {
        let fp = FingerprintResult {
            duration: 215,
            fingerprint: "AQAA+test/fp=1".into(),
        };
        let url = build_lookup_url("my&key#1", &fp);
        assert!(url.contains("client=my%26key%231"), "url = {url}");
        assert!(url.contains("duration=215"), "url = {url}");
        assert!(
            url.contains("fingerprint=AQAA%2Btest%2Ffp%3D1"),
            "url = {url}"
        );
    }
}
