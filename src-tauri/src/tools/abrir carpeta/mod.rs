use serde_json::{Value, Map};
use std::path::PathBuf;

const MAPA_PATH: &str = "src/tools/abrir carpeta/mapa_carpetas.json";

fn cargar_mapa() -> Result<Map<String, Value>, String> {
    let contenido = std::fs::read_to_string(MAPA_PATH)
        .map_err(|e| format!("No se pudo leer el mapa de carpetas: {}", e))?;
    let mapa: Value = serde_json::from_str(&contenido)
        .map_err(|e| format!("El mapa de carpetas no es JSON valido: {}", e))?;
    mapa.as_object()
        .cloned()
        .ok_or_else(|| "El mapa de carpetas debe ser un objeto".into())
}

fn normalizar(s: &str) -> String {
    let tildes = [
        ('á', 'a'), ('é', 'e'), ('í', 'i'), ('ó', 'o'), ('ú', 'u'),
        ('ñ', 'n'), ('ü', 'u'),
    ];
    let mut resultado = s.to_lowercase();
    for (origen, destino) in tildes {
        resultado = resultado.replace(origen, &destino.to_string());
    }
    resultado
}

fn encontrar_ruta(nombre: &str, nodo: &Value) -> Option<PathBuf> {
    let mut ruta = PathBuf::new();
    recorrer_buscando(nombre, nodo, &mut ruta)
}

fn recorrer_buscando(nombre: &str, nodo: &Value, ruta: &mut PathBuf) -> Option<PathBuf> {
    let obj = nodo.as_object()?;
    let nombre_lower = normalizar(nombre);
    let mut nueva = ruta.clone();

    if let Some(ubicacion) = obj.get("ubicacion") {
        nueva.push(ubicacion.as_str()?);
    }

    if let Some(actual) = obj.get("subcarpetas").and_then(|s| s.as_object()) {
        for (hijo, valor) in actual {
            nueva.push(hijo.clone());
            if normalizar(hijo) == nombre_lower {
                return Some(nueva);
            }
            if let Some(encontrado) = recorrer_buscando(nombre, valor, &mut nueva) {
                return Some(encontrado);
            }
            nueva.pop();
        }
    }

    None
}

pub fn abrir_carpeta(params: &Map<String, Value>) -> Result<String, String> {
    let nombre = params
        .get("nombre")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Falta el parametro 'nombre'".to_string())?;

    let mapa = cargar_mapa()?;

    let ruta = {
        let mut resultado = None;
        for (_, nodo) in &mapa {
            if let Some(p) = encontrar_ruta(nombre, nodo) {
                resultado = Some(p);
                break;
            }
        }
        resultado
    }
    .ok_or_else(|| format!("No encontre la carpeta '{}'", nombre))?;

    if !ruta.is_dir() {
        return Err(format!("La carpeta '{}' no existe en disco", nombre));
    }

    open::that(&ruta)
        .map_err(|e| format!("No pude abrir la carpeta: {}", e))?;

    Ok("listo".to_string())
}