use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[path = "abrir carpeta/mod.rs"]
mod abrir_carpeta;
#[path = "busqueda web/mod.rs"]
mod busqueda_web;

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct ToolParam {
    pub nombre: String,
    pub tipo: String,
    pub obligatorio: bool,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct Tool {
    pub nombre: String,
    pub descripcion: String,
    pub params: Vec<ToolParam>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct ToolCall {
    pub tool: String,
    pub params: Map<String, Value>,
}

const TOOLS_PATH: &str = "src/tools/tools.json";

pub fn cargar_tools() -> Result<Vec<Tool>, String> {
    let contenido = std::fs::read_to_string(TOOLS_PATH)
        .map_err(|e| format!("No se pudo leer tools.json: {}", e))?;
    serde_json::from_str(&contenido)
        .map_err(|e| format!("tools.json no es JSON valido: {}", e))
}

pub fn construir_prompt_tools() -> Result<String, String> {
    let tools = cargar_tools()?;

    let mut descripcion = String::new();
    for tool in &tools {
        let params: Vec<String> = tool
            .params
            .iter()
            .map(|p| p.nombre.clone())
            .collect();
        descripcion.push_str(&format!(
            "- {}: {}. Parametros: {{{}}}\n",
            tool.nombre,
            tool.descripcion,
            params.join(", ")
        ));
    }

    Ok(format!(
        "Tienes estas herramientas disponibles por si el usuario te lo pide:\n{}\n\
         Reglas para usar herramientas:\n\
         - USA una herramienta SOLO si el usuario te da una orden directa y explicita de ejecutarla \
         (ej: \"abre la carpeta animaciones\", \"busca el clima en internet\").\n\
         - El nombre del parametro debe tomarse tal cual lo dijo el usuario, sin traducir ni inventar.\n\
         - NO uses herramientas para conversacion, saludos, preguntas generales o temas personales.\n\
         - Si el usuario menciona una accion de forma figurativa o como ejemplo, es conversacion.\n\
         - Si no estas seguro de que sea una orden, responde en texto plano normal.\n\
         Formato de respuesta para una orden:\n\
         {{\"tool\": \"nombre_de_la_herramienta\", \"params\": {{\"parametro\": \"valor\"}}}}\n\
         Ejemplo: {{\"tool\": \"abrir_carpeta\", \"params\": {{\"nombre\": \"animaciones\"}}}}\n\
         En cualquier otro caso, responde normalmente en texto plano, sin JSON.",
        descripcion
    ))
}

pub fn ejecutar_tool(tool_call: &ToolCall) -> Result<String, String> {
    match tool_call.tool.as_str() {
        "abrir_carpeta" => abrir_carpeta::abrir_carpeta(&tool_call.params),
        "buscar_web" => busqueda_web::buscar_web(&tool_call.params),
        otra => Err(format!("La tool '{}' no esta registrada", otra)),
    }
}