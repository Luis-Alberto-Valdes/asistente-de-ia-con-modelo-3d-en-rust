#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::{Arc, Mutex};

#[path = "modelos de IA/whisper/mod.rs"]
mod whisper;
#[path = "modelos de IA/piper/mod.rs"]
mod piper;
#[path = "modelos de IA/llama/mod.rs"]
mod llama;
#[path = "tools/mod.rs"]
mod tools;

struct PeticionVoz {
    audio: Vec<f32>,
    respuesta: tokio::sync::oneshot::Sender<Result<String, String>>,
}

struct AppState {
    piper_engine: piper::PiperState,
    llama_engine: llama::LlamaState,
    whisper_engine: whisper::WhisperState,
    cola_tx: tokio::sync::mpsc::UnboundedSender<PeticionVoz>,
}

fn inicializar_motores() -> std::result::Result<(AppState, tokio::sync::mpsc::UnboundedReceiver<PeticionVoz>), Box<dyn std::error::Error>> {
    let piper_engine = piper::inicializar()?;
    let llama_engine = llama::inicializar()?;
    let whisper_engine = whisper::inicializar()?;

    let (cola_tx, cola_rx) = tokio::sync::mpsc::unbounded_channel();

    Ok((
        AppState {
            piper_engine,
            llama_engine,
            whisper_engine,
            cola_tx,
        },
        cola_rx,
    ))
}

fn ejecutar_cola_voz(
    estado: Arc<Mutex<AppState>>,
    mut rx: tokio::sync::mpsc::UnboundedReceiver<PeticionVoz>,
    app_handle: tauri::AppHandle,
) {
    let (tts_session, rodio_player, config) = {
        let app_state = estado.lock().unwrap_or_else(|e| e.into_inner());
        (
            app_state.piper_engine.session.clone(),
            app_state.piper_engine.player.clone(),
            app_state.piper_engine.config.clone(),
        )
    };

    let encoder = match piper::construir_encoder(&config) {
        Ok(e) => e,
        Err(err) => {
            eprintln!("{}", err);
            return;
        }
    };

    while let Some(peticion) = rx.blocking_recv() {
        let resultado = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let whisper_engine = estado
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .whisper_engine
                .clone();

            let texto = match whisper::procesar_audio(&whisper_engine, peticion.audio) {
                Ok(t) => t,
                Err(e) => {
                    let _ = peticion.respuesta.send(Err(e));
                    return;
                }
            };

            if texto.trim().is_empty() {
                let _ = peticion.respuesta.send(Ok(String::new()));
                return;
            }

            let prompt_tools = tools::construir_prompt_tools().unwrap_or_default();
            let llama_engine = estado
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .llama_engine
                .clone();

            let respuesta = match llama::generar_respuesta(&llama_engine, &texto, &prompt_tools, true) {
                Ok(r) => r,
                Err(e) => {
                    let _ = peticion.respuesta.send(Err(e));
                    return;
                }
            };

            let texto_tts = if let Ok(tool_call) = serde_json::from_str::<tools::ToolCall>(&respuesta) {
                match tools::ejecutar_tool(&tool_call) {
                    Ok(msj) => msj,
                    Err(e) => format!("No pude hacer eso: {}", e),
                }
            } else {
                respuesta
            };

            if let Err(e) = piper::hablar(&encoder, &tts_session, &rodio_player, &config, &texto_tts, &app_handle) {
                eprintln!("{}", e);
            }
            piper::esperar_fin_habla(&rodio_player);

            let _ = peticion.respuesta.send(Ok(texto));
        }));

        if let Err(panico) = resultado {
            eprintln!("⚠️ La petición de voz falló con un pánico: {:?}", panico);
        }
    }
}

#[tauri::command]
async fn procesar_audio_whisper(
    muestras: Vec<f32>,
    state: tauri::State<'_, Arc<Mutex<AppState>>>,
) -> std::result::Result<String, String> {
    if muestras.is_empty() {
        return Err("El buffer de audio está vacío".to_string());
    }

    let cola_tx = state
        .lock()
        .map_err(|_| "Error de concurrencia en el estado")?
        .cola_tx
        .clone();

    let (respuesta_tx, respuesta_rx) = tokio::sync::oneshot::channel();
    cola_tx
        .send(PeticionVoz {
            audio: muestras,
            respuesta: respuesta_tx,
        })
        .map_err(|_| "El pipeline de voz no está disponible".to_string())?;

    respuesta_rx
        .await
        .map_err(|_| "El pipeline de voz se cerró inesperadamente".to_string())?
}

#[tokio::main]
async fn main() {
    std::env::set_var("GGML_VULKAN", "1");
    println!("🔌 Interfaz de aceleración por hardware inyectada.");

    std::panic::set_hook(Box::new(|info| {
        log::error!("PANICO: {}", info);
    }));

    let (estado_ia, cola_rx) = match inicializar_motores() {
        Ok((estado, rx)) => (Arc::new(Mutex::new(estado)), rx),
        Err(e) => {
            eprintln!("❌ Error crítico al inicializar los modelos reales: {}", e);
            std::process::exit(1)
        }
    };

    println!("🔄 Sincronización de IA completada con éxito. Ejecutando autodiagnóstico del LLM...");

    // Autodiagnóstico: prueba rápida del LLM
    {
        let llama_engine = estado_ia.lock().unwrap().llama_engine.clone();
        let test_input = "Escribe una frase corta en español.";
        match llama::generar_respuesta(&llama_engine, test_input, "", false) {
            Ok(resp) => println!("✅ LLM responde: \"{}\"", resp),
            Err(e) => eprintln!("❌ Error en LLM: {}", e),
        }
    }

    println!("🔄 Abriendo Tauri...");
    let estado_worker = estado_ia.clone();
    tauri::Builder::default()
        .plugin(
            tauri_plugin_log::Builder::new()
                .targets([
                    tauri_plugin_log::Target::new(tauri_plugin_log::TargetKind::Stdout),
                    tauri_plugin_log::Target::new(tauri_plugin_log::TargetKind::LogDir {
                        file_name: Some("asistente.log".into()),
                    }),
                ])
                .level(log::LevelFilter::Info)
                .build(),
        )
        .manage(estado_ia)
        .setup(move |app| {
            let handle = app.handle().clone();
            std::thread::Builder::new()
                .name("cola-voz".into())
                .spawn(move || ejecutar_cola_voz(estado_worker, cola_rx, handle))
                .expect("No se pudo lanzar el worker de la cola de voz");
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![procesar_audio_whisper])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}