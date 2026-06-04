use std::collections::HashMap;

use serde::Deserialize;
use tracing::debug;

#[derive(Debug, Deserialize)]
pub struct OpenChainResponse {
    pub ok: bool,
    pub result: OpenChainResult,
}

#[derive(Debug, Deserialize)]
pub struct OpenChainResult {
    pub function: HashMap<String, Option<Vec<SignatureEntry>>>,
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

pub struct SignatureCache {
    cache: HashMap<[u8; 4], Option<Vec<String>>>,
    client: reqwest::Client,
}

impl SignatureCache {
    pub fn new() -> Self {
        Self {
            cache: HashMap::new(),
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

    pub fn get_cached(&self, selector: [u8; 4]) -> Option<&Option<Vec<String>>> {
        self.cache.get(&selector)
    }

    pub async fn prefetch_selectors(&mut self, selectors: Vec<[u8; 4]>) {
        for selector in selectors {
            self.resolve(selector).await;
        }
    }

    #[cfg(test)]
    pub(crate) fn insert(&mut self, selector: [u8; 4], value: Option<Vec<String>>) {
        self.cache.insert(selector, value);
    }

    pub fn into_map(self) -> HashMap<[u8; 4], Vec<String>> {
        self.cache
            .into_iter()
            .filter_map(|(k, v)| v.map(|sigs| (k, sigs)))
            .collect()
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
    fn into_map_filters_out_negative_entries() {
        let mut cache = SignatureCache::new();
        let hit_sel = [0xa9, 0x05, 0x9c, 0xbb];
        let miss_sel = [0xde, 0xad, 0xbe, 0xef];
        cache.insert(hit_sel, Some(vec!["transfer(address,uint256)".to_string()]));
        cache.insert(miss_sel, None);

        let map = cache.into_map();
        assert_eq!(map.len(), 1);
        assert!(map.contains_key(&hit_sel));
        assert!(!map.contains_key(&miss_sel));
    }
}
