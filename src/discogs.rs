use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use reqwest::blocking::Client;

use crate::models::TrackInfo;
use crate::rate_limiter::RateLimiter;

/// URL de base de l'API Discogs
const BASE_URL: &str = "https://api.discogs.com";

/// TTL par défaut du cache Discogs : 90 jours (utilisé dans les tests)
#[cfg(test)]
const DISCOGS_DEFAULT_CACHE_TTL_SECS: i64 = 90 * 86400;

/// Détails complets d'une release Discogs
pub struct ReleaseDetails {
    pub artist: Option<String>,
    pub album: Option<String>,
    pub year: Option<u32>,
    pub genre: Option<String>,
    #[allow(dead_code)]
    pub tracks: Vec<DiscogsTrack>,
    pub cover_url: Option<String>,
}

/// Piste issue de la tracklist Discogs
#[allow(dead_code)]
pub struct DiscogsTrack {
    pub position: String,
    pub title: String,
}

/// Client HTTP pour interroger l'API Discogs
pub struct DiscogsClient {
    client: Client,
    token: String,
    rate_limiter: Arc<RateLimiter>,
}

impl DiscogsClient {
    /// Crée un nouveau client Discogs avec le token et le limiteur de débit fournis
    pub fn new(token: String, rate_limiter: Arc<RateLimiter>) -> Result<Self> {
        let client = Client::builder()
            .user_agent(concat!("music-sorter/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(10))
            .gzip(true)
            .pool_max_idle_per_host(4)
            .build()?;

        Ok(Self {
            client,
            token,
            rate_limiter,
        })
    }

    /// Recherche en lisant uniquement le cache JSON
    pub fn search_release_cached(
        cache: &crate::cache::Cache,
        artist: &str,
        album: &str,
        ttl_secs: i64,
    ) -> Result<Option<(TrackInfo, Option<String>)>> {
        let key = crate::cache_keys::api_key(&format!("{}|{}", artist, album));
        if let Some(json_str) = cache.lookup_api("discogs_search", &key, ttl_secs)? {
            let json: serde_json::Value = serde_json::from_str(&json_str)?;
            return Ok(parse_search_response(&json));
        }
        Ok(None)
    }

    /// Détails de release en lisant uniquement le cache JSON
    pub fn get_release_details_cached(
        cache: &crate::cache::Cache,
        resource_url: &str,
        ttl_secs: i64,
    ) -> Result<Option<ReleaseDetails>> {
        let key = crate::cache_keys::api_key(resource_url);
        if let Some(json_str) = cache.lookup_api("discogs_release", &key, ttl_secs)? {
            let json: serde_json::Value = serde_json::from_str(&json_str)?;
            return Ok(parse_release_details(&json));
        }
        Ok(None)
    }

    /// Recherche avec cache : lit puis fallback HTTP + record
    pub fn search_release_with_cache(
        &self,
        cache: &crate::cache::Cache,
        artist: &str,
        album: &str,
        ttl_secs: i64,
    ) -> Result<Option<(TrackInfo, Option<String>)>> {
        if let Some(hit) = Self::search_release_cached(cache, artist, album, ttl_secs)? {
            return Ok(Some(hit));
        }

        let url = build_search_url(artist, album);

        // Token transmis en en-tête (jamais dans l'URL), avec retry sur erreurs transitoires.
        let response = match crate::retry::get_with_retry(Some(&self.rate_limiter), || {
            self.client
                .get(&url)
                .header("Authorization", self.auth_header())
        }) {
            Some(r) => r,
            None => return Ok(None),
        };
        let body = response.text()?;
        let key = crate::cache_keys::api_key(&format!("{}|{}", artist, album));
        cache.record_api("discogs_search", &key, &body)?;
        let json: serde_json::Value = serde_json::from_str(&body)?;
        Ok(parse_search_response(&json))
    }

    /// Détails avec cache : lit puis fallback HTTP + record
    pub fn get_release_details_with_cache(
        &self,
        cache: &crate::cache::Cache,
        resource_url: &str,
        ttl_secs: i64,
    ) -> Result<Option<ReleaseDetails>> {
        if let Some(hit) = Self::get_release_details_cached(cache, resource_url, ttl_secs)? {
            return Ok(Some(hit));
        }

        let response = match crate::retry::get_with_retry(Some(&self.rate_limiter), || {
            self.client
                .get(resource_url)
                .header("Authorization", self.auth_header())
        }) {
            Some(r) => r,
            None => return Ok(None),
        };
        let body = response.text()?;
        let key = crate::cache_keys::api_key(resource_url);
        cache.record_api("discogs_release", &key, &body)?;
        let json: serde_json::Value = serde_json::from_str(&body)?;
        Ok(parse_release_details(&json))
    }

    /// Télécharge une image depuis son URL avec authentification Discogs
    pub fn fetch_image(&self, image_url: &str) -> Result<Vec<u8>> {
        let response = match crate::retry::get_with_retry(Some(&self.rate_limiter), || {
            self.client
                .get(image_url)
                .header("Authorization", self.auth_header())
        }) {
            Some(r) => r,
            None => anyhow::bail!("Échec du téléchargement de l'image Discogs : {}", image_url),
        };

        let bytes = response.bytes()?;
        Ok(bytes.to_vec())
    }

    /// En-tête d'authentification Discogs. Le token ne transite ainsi jamais par l'URL.
    fn auth_header(&self) -> String {
        format!("Discogs token={}", self.token)
    }
}

/// Construit l'URL de recherche Discogs. Le token n'y figure **jamais** : il est
/// transmis via l'en-tête `Authorization` pour éviter toute fuite dans les logs.
fn build_search_url(artist: &str, album: &str) -> String {
    format!(
        "{}/database/search?artist={}&release_title={}&type=release&per_page=5",
        BASE_URL,
        url_encode(artist),
        url_encode(album),
    )
}

/// Encode les caractères spéciaux pour les paramètres d'URL (RFC 3986)
fn url_encode(s: &str) -> String {
    crate::retry::percent_encode(s)
}

/// Parse la réponse de recherche Discogs
/// Le format du titre est "Artiste - Album"
fn parse_search_response(resp: &serde_json::Value) -> Option<(TrackInfo, Option<String>)> {
    let results = resp["results"].as_array()?;
    let first = results.first()?;

    // Le titre Discogs est au format "Artiste - Album"
    let title_raw = first["title"].as_str().unwrap_or("");
    let (artist, album) = if let Some(idx) = title_raw.find(" - ") {
        let a = &title_raw[..idx];
        let b = &title_raw[idx + 3..];
        (Some(a.to_string()), Some(b.to_string()))
    } else {
        (None, Some(title_raw.to_string()))
    };

    // L'année peut être une chaîne ou un nombre dans le JSON
    let year = first["year"]
        .as_str()
        .and_then(|y| y.parse::<u32>().ok())
        .or_else(|| first["year"].as_u64().map(|y| y as u32));

    // Le genre est dans le tableau genre[0]
    let genre = first["genre"]
        .as_array()
        .and_then(|g| g.first())
        .and_then(|g| g.as_str())
        .map(|g| g.to_string());

    let resource_url = first["resource_url"].as_str().map(|u| u.to_string());

    let is_comp = artist
        .as_deref()
        .map(crate::models::is_various_artists)
        .unwrap_or(false);
    let info = TrackInfo {
        artist,
        album,
        year,
        genre,
        title: None,
        track_number: None,
        total_tracks: None,
        cover_art: None,
        album_artist: None,
        is_compilation: is_comp,
        normalized: false,
    };

    Some((info, resource_url))
}

/// Parse les détails complets d'une release Discogs
fn parse_release_details(resp: &serde_json::Value) -> Option<ReleaseDetails> {
    // L'artiste est dans artists[0].name
    let artist = resp["artists"][0]["name"].as_str().map(|s| s.to_string());

    let album = resp["title"].as_str().map(|s| s.to_string());

    // L'année peut être une chaîne ou un nombre
    let year = resp["year"]
        .as_u64()
        .map(|y| y as u32)
        .or_else(|| resp["year"].as_str().and_then(|y| y.parse::<u32>().ok()));

    // Le genre est dans genres[0]
    let genre = resp["genres"]
        .as_array()
        .and_then(|g| g.first())
        .and_then(|g| g.as_str())
        .map(|g| g.to_string());

    // Tracklist : on extrait position et titre
    let tracks = resp["tracklist"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|t| {
                    let position = t["position"].as_str().unwrap_or("").to_string();
                    let title = t["title"].as_str()?.to_string();
                    Some(DiscogsTrack { position, title })
                })
                .collect()
        })
        .unwrap_or_default();

    // Image de couverture : préférer type "primary", sinon la première image
    let cover_url = resp["images"].as_array().and_then(|images| {
        images
            .iter()
            .find(|img| img["type"].as_str() == Some("primary"))
            .or_else(|| images.first())
            .and_then(|img| img["uri"].as_str())
            .map(|u| u.to_string())
    });

    Some(ReleaseDetails {
        artist,
        album,
        year,
        genre,
        tracks,
        cover_url,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_discogs_search_uses_cache_when_present() {
        let dir = tempfile::tempdir().unwrap();
        let cache = crate::cache::Cache::open(dir.path()).unwrap();
        let json = r#"{"results":[{"title":"Boards of Canada - Geogaddi","year":"2002","resource_url":"https://api.discogs.com/releases/123"}]}"#;
        let key = crate::cache_keys::api_key(&format!("{}|{}", "Boards of Canada", "Geogaddi"));
        cache.record_api("discogs_search", &key, json).unwrap();

        let result = DiscogsClient::search_release_cached(
            &cache,
            "Boards of Canada",
            "Geogaddi",
            DISCOGS_DEFAULT_CACHE_TTL_SECS,
        )
        .unwrap();
        assert!(result.is_some());
        let (info, _) = result.unwrap();
        assert_eq!(info.artist, Some("Boards of Canada".into()));
    }

    #[test]
    fn test_discogs_release_details_uses_cache() {
        let dir = tempfile::tempdir().unwrap();
        let cache = crate::cache::Cache::open(dir.path()).unwrap();
        let json = r#"{"title":"Geogaddi","year":2002,"artists":[{"name":"Boards of Canada"}],"genres":["Electronic"],"tracklist":[],"images":[]}"#;
        let url = "https://api.discogs.com/releases/123";
        let key = crate::cache_keys::api_key(url);
        cache.record_api("discogs_release", &key, json).unwrap();

        let result =
            DiscogsClient::get_release_details_cached(&cache, url, DISCOGS_DEFAULT_CACHE_TTL_SECS)
                .unwrap();
        assert!(result.is_some());
    }

    #[test]
    fn test_build_search_url_excludes_token() {
        let url = build_search_url("Boards of Canada", "Geogaddi");
        assert!(url.contains("artist=Boards%20of%20Canada"), "url = {url}");
        assert!(url.contains("release_title=Geogaddi"), "url = {url}");
        assert!(url.contains("type=release"), "url = {url}");
        assert!(url.contains("per_page=5"), "url = {url}");
        // Le token ne doit JAMAIS apparaître dans l'URL (surface de fuite en logs).
        assert!(
            !url.contains("token"),
            "le token ne doit pas être dans l'URL : {url}"
        );
    }

    #[test]
    fn test_parse_search_response() {
        // Réponse simulée avec "Boards of Canada - Geogaddi"
        let json = serde_json::json!({
            "results": [{
                "title": "Boards of Canada - Geogaddi",
                "year": "2002",
                "genre": ["Electronic"],
                "resource_url": "https://api.discogs.com/releases/12345"
            }]
        });

        let (info, resource_url) = parse_search_response(&json).unwrap();
        assert_eq!(info.artist, Some("Boards of Canada".into()));
        assert_eq!(info.album, Some("Geogaddi".into()));
        assert_eq!(info.year, Some(2002));
        assert_eq!(info.genre, Some("Electronic".into()));
        assert_eq!(
            resource_url,
            Some("https://api.discogs.com/releases/12345".into())
        );
    }

    #[test]
    fn test_parse_search_response_empty() {
        // Résultats vides : doit retourner None
        let json = serde_json::json!({ "results": [] });
        let result = parse_search_response(&json);
        assert!(result.is_none());
    }

    #[test]
    fn test_parse_release_details() {
        // Réponse simulée avec tracklist et image primaire
        let json = serde_json::json!({
            "title": "Geogaddi",
            "year": 2002,
            "artists": [{ "name": "Boards of Canada" }],
            "genres": ["Electronic"],
            "tracklist": [
                { "position": "A1", "title": "Ready Let's Go" },
                { "position": "A2", "title": "Music Is Math" }
            ],
            "images": [
                { "type": "secondary", "uri": "https://img.discogs.com/secondary.jpg" },
                { "type": "primary", "uri": "https://img.discogs.com/primary.jpg" }
            ]
        });

        let details = parse_release_details(&json).unwrap();
        assert_eq!(details.artist, Some("Boards of Canada".into()));
        assert_eq!(details.album, Some("Geogaddi".into()));
        assert_eq!(details.year, Some(2002));
        assert_eq!(details.genre, Some("Electronic".into()));
        assert_eq!(details.tracks.len(), 2);
        assert_eq!(details.tracks[0].position, "A1");
        assert_eq!(details.tracks[1].title, "Music Is Math");
        // L'image primaire doit être préférée
        assert_eq!(
            details.cover_url,
            Some("https://img.discogs.com/primary.jpg".into())
        );
    }

    #[test]
    fn test_parse_release_details_fallback_image() {
        // Pas d'image primaire : utiliser la première image disponible
        let json = serde_json::json!({
            "title": "Geogaddi",
            "year": 2002,
            "artists": [{ "name": "Boards of Canada" }],
            "genres": ["Electronic"],
            "tracklist": [],
            "images": [
                { "type": "secondary", "uri": "https://img.discogs.com/first.jpg" },
                { "type": "secondary", "uri": "https://img.discogs.com/second.jpg" }
            ]
        });

        let details = parse_release_details(&json).unwrap();
        // Doit utiliser la première image en l'absence d'image primaire
        assert_eq!(
            details.cover_url,
            Some("https://img.discogs.com/first.jpg".into())
        );
    }

    #[test]
    fn test_build_search_url_encodes_special_chars_and_utf8() {
        let url = build_search_url("Florence + The Machine", "100% #1 Björk");
        assert!(
            url.contains("artist=Florence%20%2B%20The%20Machine"),
            "url = {url}"
        );
        assert!(
            url.contains("release_title=100%25%20%231%20Bj%C3%B6rk"),
            "url = {url}"
        );
    }
}
