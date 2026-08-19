use serde_json::{Value, Map};

pub fn buscar_web(params: &Map<String, Value>) -> Result<String, String> {
    let query = params
        .get("query")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Falta el parametro 'query'".to_string())?;

    let url = format!("https://www.google.com/search?q={}", url_escape(query));
    open::that(&url)
        .map_err(|e| format!("No pude abrir el navegador: {}", e))?;

    Ok("listo".to_string())
}

fn url_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.as_bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(*b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}