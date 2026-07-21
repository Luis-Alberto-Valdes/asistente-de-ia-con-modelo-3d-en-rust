// Previene que se abra la ventana negra de la consola en Windows cuando ejecutas Tauri en producción
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::collections::HashMap;
use std::num::NonZero;
use std::sync::{Arc, Mutex};
use ort::session::Session;
use ort::ep::ExecutionProviderDispatch;
use crossbeam_channel::{unbounded, Sender, Receiver};
use yamabiko_whisper::{OnlineAsrModel, VadModel, AsrPipeline, AudioInputConfig};
use rodio::stream::DeviceSinkBuilder;
use rodio::Player;
use serde::Deserialize;
use piper_plus_g2p::{PhonemizerRegistry, PiperEncoder, UnknownTokenMode};
use piper_plus_g2p::spanish::SpanishPhonemizer;

// =========================================================================
// Config del modelo Piper-Plus (cargado desde config.json)
// =========================================================================
#[derive(Deserialize, Clone)]
struct PiperConfig {
    phoneme_id_map: HashMap<String, Vec<i64>>,
    inference: InferenceConfig,
    language_id_map: HashMap<String, i64>,
    audio: AudioConfig,
}

#[derive(Deserialize, Clone)]
struct InferenceConfig {
    noise_scale: f64,
    length_scale: f64,
    noise_w: f64,
}

#[derive(Deserialize, Clone)]
struct AudioConfig {
    sample_rate: u32,
}

// Estado global de Tauri
struct AppState {
    tts_session: Arc<Mutex<Session>>,
    rodio_player: Arc<Player>,
    config: PiperConfig,
}

fn cargar_config() -> Result<PiperConfig, Box<dyn std::error::Error>> {
    let config_str = std::fs::read_to_string("models/piper-multi-lang-config.json")?;
    let config: PiperConfig = serde_json::from_str(&config_str)?;
    Ok(config)
}

fn inicializar_motores() -> Result<AppState, Box<dyn std::error::Error>> {
    let config = cargar_config()?;

    println!("🔊 Cargando modelo Piper-Plus ONNX...");
    let tts_session = Session::builder()?
        .with_execution_providers([
            ExecutionProviderDispatch::from(ort::ep::CPUExecutionProvider::default()),
        ])?
        .commit_from_file("models/piper-multi-lang.onnx")?;

    println!("🔊 Inicializando salida de audio con rodio...");
    let rodio_sink_handle = DeviceSinkBuilder::open_default_sink()
        .map_err(|e| format!("Error al abrir dispositivo de audio: {}", e))?;
    let rodio_player = Player::connect_new(rodio_sink_handle.mixer());
    Box::leak(Box::new(rodio_sink_handle));

    println!("✨ Piper-Plus listo. Sample rate: {} Hz", config.audio.sample_rate);
    Ok(AppState {
        tts_session: Arc::new(Mutex::new(tts_session)),
        rodio_player: Arc::new(rodio_player),
        config,
    })
}

// 2. Comando de Tauri: recibe texto → Piper-Plus TTS → rodio
#[tauri::command]
async fn enviar_pregunta(
    texto: String, 
    state: tauri::State<'_, Arc<Mutex<AppState>>>
) -> Result<String, String> {
    let app = state.lock().map_err(|_| "Error de concurrencia en el estado")?;
    let (tx_piper, rx_piper): (Sender<String>, Receiver<String>) = unbounded();

    println!("💬 Usuario dice: \"{}\"", texto);

    let tts_session = app.tts_session.clone();
    let rodio_player = app.rodio_player.clone();
    let encoder = PiperEncoder::new(app.config.phoneme_id_map.clone(), UnknownTokenMode::Skip)
        .map_err(|e| format!("Error clonando encoder: {}", e))?;
    let config = app.config.clone();

    let _ = tx_piper.send(texto);

    drop(app);

    tokio::spawn(async move {
        let phonemizer = SpanishPhonemizer::new();

        let mut registry = PhonemizerRegistry::new();
        registry.register("es", Box::new(phonemizer));

        while let Ok(frase) = rx_piper.recv() {
            if frase.trim().is_empty() { continue; }
            println!("\n=== [PIPER-PLUS] TEXTO: \"{}\" ===", frase);

            let oraciones: Vec<&str> = frase.split(|c: char| c == '.' || c == '!' || c == '?')
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .collect();

            if oraciones.is_empty() { continue; }

            let phon = match registry.get("es") {
                Some(p) => p,
                None => { eprintln!("❌ Phonemizer no encontrado"); continue; }
            };

            let mut audio_completo: Vec<f32> = Vec::new();
            let silencio_len = (config.audio.sample_rate as f32 * 0.25) as usize;
            let silencio = vec![0.0f32; silencio_len];

            for (i, oracion) in oraciones.iter().enumerate() {
                println!("  [Oración {}]: \"{}\"", i + 1, oracion);

                let (tokens, prosody) = match phon.phonemize_with_prosody(oracion) {
                    Ok(t) => t,
                    Err(e) => { eprintln!("❌ Error fonemizando: {}", e); continue; }
                };
                println!("    IPA tokens: {:?}", tokens);

                let (phoneme_ids, prosody_features) = match encoder.encode_with_prosody(&tokens, &prosody) {
                    Ok(r) => r,
                    Err(e) => { eprintln!("❌ Error encode: {}", e); continue; }
                };
                println!("    phoneme_ids: {} tokens", phoneme_ids.len());

                let seq_len = phoneme_ids.len();
                if seq_len == 0 { continue; }

                let lid = *config.language_id_map.get("es").unwrap_or(&3);

                use ndarray::Array;

                let input_arr = Array::from_shape_vec([1, seq_len], phoneme_ids).unwrap();
                let input_lengths_arr = Array::from_shape_vec([1], vec![seq_len as i64]).unwrap();
                let scales_arr = Array::from_shape_vec([3], vec![
                    config.inference.noise_scale as f32,
                    config.inference.length_scale as f32,
                    config.inference.noise_w as f32,
                ]).unwrap();
                let lid_arr = Array::from_shape_vec([1], vec![lid]).unwrap();

                let pf_shape = [1, seq_len, 3];
                let pf_flat: Vec<i64> = if prosody_features.len() == seq_len {
                    prosody_features.into_iter().flatten().map(|v| v as i64).collect()
                } else {
                    vec![0i64; seq_len * 3]
                };
                let prosody_arr = Array::from_shape_vec(pf_shape, pf_flat).unwrap();

                let speaker_emb_arr = Array::from_shape_vec([1, 256], vec![0.0f32; 256]).unwrap();
                let speaker_mask_arr = Array::from_shape_vec([1, 1], vec![0i64]).unwrap();

                let t_input = ort::value::Tensor::from_array(input_arr).unwrap();
                let t_lengths = ort::value::Tensor::from_array(input_lengths_arr).unwrap();
                let t_scales = ort::value::Tensor::from_array(scales_arr).unwrap();
                let t_lid = ort::value::Tensor::from_array(lid_arr).unwrap();
                let t_prosody = ort::value::Tensor::from_array(prosody_arr).unwrap();
                let t_spk = ort::value::Tensor::from_array(speaker_emb_arr).unwrap();
                let t_spk_mask = ort::value::Tensor::from_array(speaker_mask_arr).unwrap();

                let entradas = ort::inputs![
                    "input" => t_input,
                    "input_lengths" => t_lengths,
                    "scales" => t_scales,
                    "lid" => t_lid,
                    "prosody_features" => t_prosody,
                    "speaker_embedding" => t_spk,
                    "speaker_embedding_mask" => t_spk_mask
                ];

                match tts_session.lock().unwrap().run(entradas) {
                    Ok(salidas) => {
                        if let Some(audio_val) = salidas.get("output") {
                            if let Ok(muestras_audio) = audio_val.try_extract_tensor::<f32>() {
                                let num_muestras = muestras_audio.1.len();
                                println!("    Audio: {} muestras", num_muestras);

                                if num_muestras > 100 {
                                    if i > 0 {
                                        audio_completo.extend_from_slice(&silencio);
                                    }
                                    audio_completo.extend_from_slice(&muestras_audio.1.to_vec());
                                }
                            }
                        }
                    }
                    Err(e) => eprintln!("❌ Falló inferencia: {:?}", e),
                }
            }

            if !audio_completo.is_empty() {
                let buffer = rodio::buffer::SamplesBuffer::new(
                    NonZero::new(1).unwrap(),
                    NonZero::new(config.audio.sample_rate).unwrap(),
                    audio_completo,
                );
                rodio_player.append(buffer);
                println!("  ✅ Audio completo enviado a rodio!");
            }
            println!("=== [PIPER-PLUS] FIN ===\n");
        }
    });

    Ok("TTS activo".to_string())
}

// 3. Comando de Tauri 2: Tu función intacta de Yamabiko (Whisper + Silero VAD)
#[tauri::command]
async fn procesar_audio_whisper(muestras: Vec<f32>) -> Result<String, String> {
    if muestras.is_empty() { return Err("El buffer de audio está vacío".to_string()); }
    println!("🎙️ Recibidos {} bytes de audio filtrado desde React...", muestras.len() * 4);

    let asr_model = OnlineAsrModel::load("models/whisper-tiny.bin")
        .map_err(|e| format!("Error al cargar el modelo Whisper: {:?}", e))?;
    let vad_model = VadModel::load("models/silero_vad.bin")
        .map_err(|e| format!("Error al cargar el modelo Silero VAD: {:?}", e))?;
    let processor = asr_model.create_processor_with_vad("es", &vad_model)
        .map_err(|e| format!("Error al acoplar el procesador con VAD: {:?}", e))?;

    let audio_config = AudioInputConfig::new(16000, 1);
    let mut whisper_pipeline = AsrPipeline::new(processor, audio_config)
        .map_err(|e| format!("Error al inicializar el pipeline de audio: {:?}", e))?;

    println!("⚡ Transcribiendo mediante la arquitectura nativa de Yamabiko...");
    let inner_processor = whisper_pipeline.processor_mut();
    inner_processor.insert_audio_chunk(&muestras);

    let output = inner_processor.process()
        .map_err(|e| format!("Error en la inferencia de Yamabiko: {:?}", e))?;

    let mut texto_transcrito = String::new();
    for word in output.committed { texto_transcrito.push_str(&word.text); texto_transcrito.push(' '); }
    if texto_transcrito.is_empty() {
        for tentative_word in output.tentative { texto_transcrito.push_str(&tentative_word.text); texto_transcrito.push(' '); }
    }

    let resultado_final = texto_transcrito.trim().to_string();
    println!("📝 Whisper entendió (Yamabiko): \"{}\"", resultado_final);
    Ok(resultado_final)
}

// 4. Función Principal de Arranque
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

    println!("🔄 Sincronización de IA completada con éxito. Abriendo Tauri...");
    tauri::Builder::default()
        .manage(estado_ia)
        .invoke_handler(tauri::generate_handler![enviar_pregunta, procesar_audio_whisper])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
