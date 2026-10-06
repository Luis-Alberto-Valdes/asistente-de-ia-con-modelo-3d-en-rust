#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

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

struct Motores {
    piper: piper::PiperState,
    llama: llama::LlamaState,
    whisper: whisper::WhisperState,
}

fn inicializar_motores() -> std::result::Result<Motores, Box<dyn std::error::Error>> {
    Ok(Motores {
        piper: piper::inicializar()?,
        llama: llama::inicializar()?,
        whisper: whisper::inicializar()?,
    })
}

fn ejecutar_cola_voz(
    motores: Motores,
    mut rx: tokio::sync::mpsc::UnboundedReceiver<PeticionVoz>,
    app_handle: tauri::AppHandle,
) {
    let encoder = match piper::construir_encoder(&motores.piper.config) {
        Ok(e) => e,
        Err(err) => {
            eprintln!("{}", err);
            return;
        }
    };

    while let Some(peticion) = rx.blocking_recv() {
        let resultado = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let texto = match whisper::procesar_audio(&motores.whisper, peticion.audio) {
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
            let respuesta = match llama::generar_respuesta(&motores.llama, &texto, &prompt_tools, true) {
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

            if let Err(e) = piper::hablar(
                &encoder,
                &motores.piper.session,
                &motores.piper.player,
                &motores.piper.config,
                &texto_tts,
                &app_handle,
            ) {
                eprintln!("{}", e);
            }
            piper::esperar_fin_habla(&motores.piper.player);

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
    cola_tx: tauri::State<'_, tokio::sync::mpsc::UnboundedSender<PeticionVoz>>,
) -> std::result::Result<String, String> {
    if muestras.is_empty() {
        return Err("El buffer de audio está vacío".to_string());
    }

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

    let motores = match inicializar_motores() {
        Ok(m) => m,
        Err(e) => {
            eprintln!("❌ Error crítico al inicializar los modelos reales: {}", e);
            std::process::exit(1)
        }
    };

    println!("🔄 Sincronización de IA completada con éxito. Ejecutando autodiagnóstico del LLM...");

    // Autodiagnóstico: prueba rápida del LLM
    {
        let test_input = "Escribe una frase corta en español.";
        match llama::generar_respuesta(&motores.llama, test_input, "", false) {
            Ok(resp) => println!("✅ LLM responde: \"{}\"", resp),
            Err(e) => eprintln!("❌ Error en LLM: {}", e),
        }
    }

    let (cola_tx, cola_rx) = tokio::sync::mpsc::unbounded_channel();

    println!("🔄 Abriendo Tauri...");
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
        .manage(cola_tx)
        .setup(move |app| {
            let handle = app.handle().clone();
            std::thread::Builder::new()
                .name("cola-voz".into())
                .spawn(move || ejecutar_cola_voz(motores, cola_rx, handle))
                .expect("No se pudo lanzar el worker de la cola de voz");
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![procesar_audio_whisper])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}