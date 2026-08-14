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
    s.chars()
        .map(|c| match c {
            'a'..='z' | 'A'..='Z' | '0'..='9' | '-' | '_' | '.' | '~' => c.to_string(),
            ' ' => "+".to_string(),
            _ => format!("%{:02X}", c as u32),
        })
        .collect()
}