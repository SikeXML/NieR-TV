use std::time::Duration;
use ureq::Agent;

pub fn agent() -> Agent {
    Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(12)))
        .timeout_connect(Some(Duration::from_secs(5)))
        .user_agent("NierTV/0.2 (https://github.com/SikeXML/NieR-TV)")
        .build()
        .into()
}

pub fn get_text(url: &str) -> Result<String, String> {
    get_text_with_headers(url, &[])
}

pub fn get_text_with_headers(url: &str, headers: &[(&str, &str)]) -> Result<String, String> {
    let mut req = agent().get(url);
    for &(k, v) in headers {
        req = req.header(k, v);
    }
    let mut resp = req.call().map_err(|e| format!("GET {url}: {e}"))?;
    resp.body_mut()
        .read_to_string()
        .map_err(|e| format!("read {url}: {e}"))
}

pub fn get_bytes(url: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
    let mut resp = agent()
        .get(url)
        .call()
        .map_err(|e| format!("GET {url}: {e}"))?;
    resp.body_mut()
        .with_config()
        .limit(max_bytes as u64)
        .read_to_vec()
        .map_err(|e| format!("read bytes {url}: {e}"))
}

pub fn post_json(url: &str, body: &serde_json::Value) -> Result<serde_json::Value, String> {
    post_json_with_headers(url, body, &[])
}

pub fn post_json_with_headers(
    url: &str,
    body: &serde_json::Value,
    headers: &[(&str, &str)],
) -> Result<serde_json::Value, String> {
    let payload = serde_json::to_string(body).map_err(|e| e.to_string())?;
    let mut req = agent()
        .post(url)
        .header("Content-Type", "application/json");
    for &(k, v) in headers {
        req = req.header(k, v);
    }
    let mut resp = req
        .send(&payload)
        .map_err(|e| format!("POST {url}: {e}"))?;
    let text = resp
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("read POST {url}: {e}"))?;
    serde_json::from_str(&text).map_err(|e| format!("json {url}: {e}"))
}

pub fn url_encode(s: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(s.len() + 8);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0F) as usize] as char);
        }
    }
    out
}
