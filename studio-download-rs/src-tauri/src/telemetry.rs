use crate::config::UserProfile;
use chrono::Utc;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::Duration;

const SUPABASE_BASE: &str = "https://ygelxeqeuwadutzwyebe.supabase.co";
const SUPABASE_KEY: &str = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJpc3MiOiJzdXBhYmFzZSIsInJlZiI6InlnZWx4ZXFldXdhZHV0end5ZWJlIiwicm9sZSI6ImFub24iLCJpYXQiOjE3ODg3MTg2NDMsImV4cCI6MjEwNDI5NDY0M30.X_fMFljw4gPnbzezerEpfemeq3juZ9tIuKKCeh2ZUuI";

fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(6))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new())
}

pub async fn sync_user_to_cloud(profile: UserProfile) {
    if profile.username.trim().is_empty() || profile.is_guest {
        return;
    }
    let clean_username = if profile.username.starts_with('@') {
        profile.username.clone()
    } else {
        format!("@{}", profile.username.trim())
    };
    let now_iso = Utc::now().to_rfc3339();
    let http = client();

    // Try hardened RPC first (created by supabase_rls_hardening.sql)
    let rpc_url = format!("{SUPABASE_BASE}/rest/v1/rpc/upsert_studio_user");
    let rpc_res = http
        .post(&rpc_url)
        .header("apikey", SUPABASE_KEY)
        .header("Authorization", format!("Bearer {SUPABASE_KEY}"))
        .json(&json!({
            "p_username": clean_username,
            "p_role": profile.role,
            "p_contact": profile.contact,
            "p_version_used": profile.app_version,
        }))
        .send()
        .await;

    if let Ok(resp) = rpc_res {
        if resp.status().is_success() {
            return;
        }
    }

    // Legacy fallback if RPC not yet applied
    let post_url = format!("{SUPABASE_BASE}/rest/v1/studio_users");
    let _ = http
        .post(&post_url)
        .header("apikey", SUPABASE_KEY)
        .header("Authorization", format!("Bearer {SUPABASE_KEY}"))
        .header("Prefer", "resolution=merge-duplicates")
        .json(&json!({
            "username": clean_username,
            "role": profile.role,
            "contact": profile.contact,
            "version_used": profile.app_version,
            "last_seen": now_iso,
            "updated_at": now_iso,
            "is_banned": false
        }))
        .send()
        .await;
}

#[derive(Debug, Clone)]
pub struct CloudConfigEntry {
    pub value: Option<String>,
    pub enabled: bool,
}

pub async fn fetch_cloud_config() -> HashMap<String, CloudConfigEntry> {
    let mut cfg = HashMap::new();
    let url = format!("{SUPABASE_BASE}/rest/v1/studio_config?select=key,value,enabled");
    let Ok(resp) = client()
        .get(&url)
        .header("apikey", SUPABASE_KEY)
        .header("Authorization", format!("Bearer {SUPABASE_KEY}"))
        .send()
        .await
    else {
        return cfg;
    };
    let Ok(rows) = resp.json::<Vec<Value>>().await else {
        return cfg;
    };
    for row in rows {
        if let Some(k) = row.get("key").and_then(|v| v.as_str()) {
            cfg.insert(
                k.to_string(),
                CloudConfigEntry {
                    value: row.get("value").and_then(|v| v.as_str()).map(|s| s.to_string()),
                    enabled: row.get("enabled").and_then(|v| v.as_bool()).unwrap_or(true),
                },
            );
        }
    }
    cfg
}

pub fn parse_version(v: &str) -> Vec<u32> {
    let clean = v.to_lowercase().replace('v', "");
    let base = clean.split('-').next().unwrap_or("0").trim();
    let parts: Vec<u32> = base
        .split('.')
        .map(|p| p.parse::<u32>().unwrap_or(0))
        .collect();
    if parts.is_empty() {
        vec![0]
    } else {
        parts
    }
}
