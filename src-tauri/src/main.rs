#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::{Arc, Mutex};
use crossbeam_channel::unbounded;

#[path = "modelos de IA/whisper/mod.rs"]
mod whisper;
#[path = "modelos de IA/piper/mod.rs"]
mod piper;
#[path = "modelos de IA/llama/mod.rs"]
mod llama;
#[path = "tools/mod.rs"]
mod tools;

struct AppState {
    piper_engine: piper::PiperState,
    llama_engine: llama::LlamaState,
    whisper_engine: whisper::WhisperState,
}

fn inicializar_motores() -> std::result::Result<AppState, Box<dyn std::error::Error>> {
    let piper_engine = piper::inicializar()?;
    let llama_engine = llama::inicializar()?;
    let whisper_engine = whisper::inicializar()?;

    Ok(AppState {
        piper_engine,
        llama_engine,
        whisper_engine,
    })
}

#[tauri::command]
async fn enviar_pregunta(
    app: tauri::AppHandle,
    texto: String, 
    state: tauri::State<'_, Arc<Mutex<AppState>>>
) -> std::result::Result<String, String> {
    let (tx_piper, rx_piper) = unbounded();

    println!("💬 Usuario dice: \"{}\"", texto);

    let (tts_session, rodio_player, config, llama_engine, prompt_tools) = {
        let app_state = state.lock().map_err(|_| "Error de concurrencia en el estado")?;
        (
            app_state.piper_engine.session.clone(),
            app_state.piper_engine.player.clone(),
            app_state.piper_engine.config.clone(),
            app_state.llama_engine.clone(),
            tools::construir_prompt_tools().unwrap_or_default(),
        )
    };

    println!("🤔 Generando respuesta con LLM...");
    let respuesta = llama::generar_respuesta(&llama_engine, &texto, &prompt_tools, true).await?;
    println!("💬 LLM responde: \"{}\"", respuesta);

    let texto_tts = if let Ok(tool_call) = serde_json::from_str::<tools::ToolCall>(&respuesta) {
        println!("🛠️ Tool detectada: {}", tool_call.tool);
        match tools::ejecutar_tool(&tool_call) {
            Ok(msj) => msj,
            Err(e) => format!("No pude hacer eso: {}", e),
        }
    } else {
        respuesta
    };

    let _ = tx_piper.send(texto_tts);

    let app_handle = app.clone();

    tokio::spawn(async move {
        piper::run_tts_pipeline(rx_piper, tts_session, rodio_player, config, app_handle).await;
    });

    Ok("TTS activo".to_string())
}

#[tauri::command]
async fn procesar_audio_whisper(
    muestras: Vec<f32>,
    state: tauri::State<'_, Arc<Mutex<AppState>>>,
) -> std::result::Result<String, String> {
    let whisper_engine = state.lock().map_err(|_| "Error de concurrencia en el estado")?.whisper_engine.clone();
    whisper::procesar_audio(&whisper_engine, muestras).await
}

#[tokio::main]
async fn main() {
    std::env::set_var("GGML_VULKAN", "1");
    println!("🔌 Interfaz de aceleración por hardware inyectada.");

    let estado_ia = match inicializar_motores() {
        Ok(estado) => Arc::new(Mutex::new(estado)),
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
        match llama::generar_respuesta(&llama_engine, test_input, "", false).await {
            Ok(resp) => println!("✅ LLM responde: \"{}\"", resp),
            Err(e) => eprintln!("❌ Error en LLM: {}", e),
        }
    }

    println!("🔄 Abriendo Tauri...");
    tauri::Builder::default()
        .manage(estado_ia)
        .invoke_handler(tauri::generate_handler![enviar_pregunta, procesar_audio_whisper])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
