use std::collections::HashMap;

use alloy_primitives::B256;
use serde::Deserialize;
use tracing::debug;

#[derive(Debug, Deserialize)]
pub struct OpenChainResponse {
    pub ok: bool,
    pub result: OpenChainResult,
}

#[derive(Debug, Deserialize)]
pub struct OpenChainResult {
    #[serde(default)]
    pub function: HashMap<String, Option<Vec<SignatureEntry>>>,
    #[serde(default)]
    pub error: HashMap<String, Option<Vec<SignatureEntry>>>,
    #[serde(default)]
    pub event: HashMap<String, Option<Vec<SignatureEntry>>>,
}

#[derive(Debug, Deserialize)]
pub struct SignatureEntry {
    pub name: String,
    pub filtered: bool,
}

pub async fn fetch_function_signature(
    client: &reqwest::Client,
    selector: [u8; 4],
) -> Option<Vec<String>> {
    let hex = format!(
        "{:02x}{:02x}{:02x}{:02x}",
        selector[0], selector[1], selector[2], selector[3]
    );
    let url = format!(
        "https://api.openchain.xyz/signature-database/v1/lookup?function=0x{hex}&filter=true"
    );

    let response = match client.get(&url).send().await {
        Ok(resp) => resp,
        Err(e) => {
            debug!("signature lookup request failed for 0x{hex}: {e}");
            return None;
        }
    };

    let parsed: OpenChainResponse = match response.json().await {
        Ok(p) => p,
        Err(e) => {
            debug!("signature lookup deserialization failed for 0x{hex}: {e}");
            return None;
        }
    };

    if !parsed.ok {
        debug!("signature lookup returned ok=false for 0x{hex}");
        return None;
    }

    let key = format!("0x{hex}");
    let entries = parsed.result.function.get(&key)?.as_ref()?;
    if entries.is_empty() {
        return None;
    }

    Some(entries.iter().map(|e| e.name.clone()).collect())
}

pub async fn fetch_error_signature(
    client: &reqwest::Client,
    selector: [u8; 4],
) -> Option<Vec<String>> {
    let hex = format!(
        "{:02x}{:02x}{:02x}{:02x}",
        selector[0], selector[1], selector[2], selector[3]
    );
    let url = format!(
        "https://api.openchain.xyz/signature-database/v1/lookup?error=0x{hex}&filter=true"
    );

    let response = match client.get(&url).send().await {
        Ok(resp) => resp,
        Err(e) => {
            debug!("error signature lookup request failed for 0x{hex}: {e}");
            return None;
        }
    };

    let parsed: OpenChainResponse = match response.json().await {
        Ok(p) => p,
        Err(e) => {
            debug!("error signature lookup deserialization failed for 0x{hex}: {e}");
            return None;
        }
    };

    if !parsed.ok {
        debug!("error signature lookup returned ok=false for 0x{hex}");
        return None;
    }

    let key = format!("0x{hex}");
    let entries = parsed.result.error.get(&key)?.as_ref()?;
    if entries.is_empty() {
        return None;
    }

    Some(entries.iter().map(|e| e.name.clone()).collect())
}

pub async fn fetch_event_signature(
    client: &reqwest::Client,
    topic: B256,
) -> Option<Vec<String>> {
    let hex = format!("{topic:x}");
    let url = format!(
        "https://api.openchain.xyz/signature-database/v1/lookup?event=0x{hex}&filter=true"
    );

    let response = match client.get(&url).send().await {
        Ok(resp) => resp,
        Err(e) => {
            debug!("event signature lookup request failed for 0x{hex}: {e}");
            return None;
        }
    };

    let parsed: OpenChainResponse = match response.json().await {
        Ok(p) => p,
        Err(e) => {
            debug!("event signature lookup deserialization failed for 0x{hex}: {e}");
            return None;
        }
    };

    if !parsed.ok {
        debug!("event signature lookup returned ok=false for 0x{hex}");
        return None;
    }

    let key = format!("0x{hex}");
    let entries = parsed.result.event.get(&key)?.as_ref()?;
    if entries.is_empty() {
        return None;
    }

    Some(entries.iter().map(|e| e.name.clone()).collect())
}

pub struct SignatureCache {
    cache: HashMap<[u8; 4], Option<Vec<String>>>,
    error_cache: HashMap<[u8; 4], Option<Vec<String>>>,
    event_cache: HashMap<B256, Option<Vec<String>>>,
    client: reqwest::Client,
}

impl SignatureCache {
    pub fn new() -> Self {
        Self {
            cache: HashMap::new(),
            error_cache: HashMap::new(),
            event_cache: HashMap::new(),
            client: reqwest::Client::new(),
        }
    }

    pub async fn resolve(&mut self, selector: [u8; 4]) -> Option<&Vec<String>> {
        if !self.cache.contains_key(&selector) {
            let result = fetch_function_signature(&self.client, selector).await;
            self.cache.insert(selector, result);
        }
        self.cache.get(&selector).and_then(|v| v.as_ref())
    }

    pub async fn resolve_error(&mut self, selector: [u8; 4]) -> Option<&Vec<String>> {
        if !self.error_cache.contains_key(&selector) {
            let result = fetch_error_signature(&self.client, selector).await;
            self.error_cache.insert(selector, result);
        }
        self.error_cache.get(&selector).and_then(|v| v.as_ref())
    }

    pub fn get_cached(&self, selector: [u8; 4]) -> Option<&Option<Vec<String>>> {
        self.cache.get(&selector)
    }

    pub async fn prefetch_selectors(&mut self, selectors: Vec<[u8; 4]>) {
        for selector in selectors {
            self.resolve(selector).await;
        }
    }

    pub async fn prefetch_error_selectors(&mut self, selectors: Vec<[u8; 4]>) {
        for selector in selectors {
            self.resolve_error(selector).await;
        }
    }

    pub async fn resolve_event(&mut self, topic: B256) -> Option<&Vec<String>> {
        if !self.event_cache.contains_key(&topic) {
            let result = fetch_event_signature(&self.client, topic).await;
            self.event_cache.insert(topic, result);
        }
        self.event_cache.get(&topic).and_then(|v| v.as_ref())
    }

    pub async fn prefetch_event_topics(&mut self, topics: Vec<B256>) {
        for topic in topics {
            self.resolve_event(topic).await;
        }
    }

    #[cfg(test)]
    pub(crate) fn insert(&mut self, selector: [u8; 4], value: Option<Vec<String>>) {
        self.cache.insert(selector, value);
    }

    #[cfg(test)]
    pub(crate) fn insert_error(&mut self, selector: [u8; 4], value: Option<Vec<String>>) {
        self.error_cache.insert(selector, value);
    }

    pub fn into_maps(
        self,
    ) -> (
        HashMap<[u8; 4], Vec<String>>,
        HashMap<[u8; 4], Vec<String>>,
        HashMap<B256, Vec<String>>,
    ) {
        let fn_sigs = self
            .cache
            .into_iter()
            .filter_map(|(k, v)| v.map(|sigs| (k, sigs)))
            .collect();
        let err_sigs = self
            .error_cache
            .into_iter()
            .filter_map(|(k, v)| v.map(|sigs| (k, sigs)))
            .collect();
        let event_sigs = self
            .event_cache
            .into_iter()
            .filter_map(|(k, v)| v.map(|sigs| (k, sigs)))
            .collect();
        (fn_sigs, err_sigs, event_sigs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn get_cached_returns_inserted_hit() {
        let mut cache = SignatureCache::new();
        let sel = [0xa9, 0x05, 0x9c, 0xbb];
        cache.insert(sel, Some(vec!["transfer(address,uint256)".to_string()]));

        let cached = cache.get_cached(sel);
        assert!(cached.is_some());
        let sigs = cached.unwrap().as_ref().unwrap();
        assert_eq!(sigs, &vec!["transfer(address,uint256)".to_string()]);
    }

    #[test]
    fn get_cached_returns_inserted_negative() {
        let mut cache = SignatureCache::new();
        let sel = [0xde, 0xad, 0xbe, 0xef];
        cache.insert(sel, None);

        let cached = cache.get_cached(sel);
        assert!(cached.is_some());
        assert!(cached.unwrap().is_none());
    }

    #[test]
    fn get_cached_returns_none_for_unknown() {
        let cache = SignatureCache::new();
        assert!(cache.get_cached([0x11, 0x22, 0x33, 0x44]).is_none());
    }

    #[test]
    fn into_maps_filters_out_negative_entries() {
        let mut cache = SignatureCache::new();
        let hit_sel = [0xa9, 0x05, 0x9c, 0xbb];
        let miss_sel = [0xde, 0xad, 0xbe, 0xef];
        let err_sel = [0x08, 0xc3, 0x79, 0xa0];
        cache.insert(hit_sel, Some(vec!["transfer(address,uint256)".to_string()]));
        cache.insert(miss_sel, None);
        cache.insert_error(err_sel, Some(vec!["Error(string)".to_string()]));

        let (fn_sigs, err_sigs, _event_sigs) = cache.into_maps();
        assert_eq!(fn_sigs.len(), 1);
        assert!(fn_sigs.contains_key(&hit_sel));
        assert!(!fn_sigs.contains_key(&miss_sel));
        assert_eq!(err_sigs.len(), 1);
        assert!(err_sigs.contains_key(&err_sel));
    }
}
