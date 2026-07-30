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
use serde::{Deserialize, Serialize};
use piper_plus_g2p::{PhonemizerRegistry, PiperEncoder, UnknownTokenMode};
use piper_plus_g2p::spanish::SpanishPhonemizer;
use std::num::NonZeroU32;
use llama_cpp_4::{LlamaBackend, LlamaModel, LlamaModelParams, LlamaContextParams, LlamaBatch, AddBos, Special, LlamaSampler};
use llama_cpp_4::model::LlamaChatMessage;
use llama_cpp_4::token_type::LlamaTokenAttr;
use tauri::Emitter;

fn peak_normalize(audio: &[f32]) -> Vec<f32> {
    if audio.is_empty() { return Vec::new(); }
    let max_val = audio.iter().map(|x| x.abs()).fold(0.01f32, f32::max);
    let scale = 1.0 / max_val;
    audio.iter().map(|&x| (x * scale).clamp(-1.0, 1.0)).collect()
}

fn trim_silence(audio: &[f32]) -> Vec<f32> {
    let window = 256;
    let threshold = 0.01f32;
    let min_keep = 2205.min(audio.len());

    if audio.len() <= min_keep { return audio.to_vec(); }

    let num_windows = audio.len() / window;
    let mut non_silent = Vec::new();
    for w in 0..num_windows {
        let start = w * window;
        let end = (start + window).min(audio.len());
        let sum_sq: f32 = audio[start..end].iter().map(|s| s * s).sum();
        let rms = (sum_sq / (end - start) as f32).sqrt();
        non_silent.push(rms > threshold);
    }

    let first = non_silent.iter().position(|&x| x).unwrap_or(0);
    let last = non_silent.iter().rposition(|&x| x).unwrap_or(num_windows - 1);

    let start = (first * window).saturating_sub(4);
    let end = ((last + 1) * window).min(audio.len()).saturating_add(4);

    if end <= start || end - start < min_keep {
        return audio.to_vec();
    }

    audio[start..end].to_vec()
}

// =========================================================================
// Config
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

struct AppState {
    tts_session: Arc<Mutex<Session>>,
    rodio_player: Arc<Player>,
    config: PiperConfig,
    llm_model: LlamaModel,
}

fn cargar_config() -> std::result::Result<PiperConfig, Box<dyn std::error::Error>> {
    let config_str = std::fs::read_to_string("models/piper-multi-lang-config.json")?;
    let config: PiperConfig = serde_json::from_str(&config_str)?;
    Ok(config)
}

fn inicializar_motores() -> std::result::Result<AppState, Box<dyn std::error::Error>> {
    let config = cargar_config()?;

    let _models_abs = std::env::current_dir()
        .map(|p| p.join("models"))
        .unwrap_or_else(|_| std::path::PathBuf::from("models"));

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

    println!("🤖 Cargando LLM (Qwen 2.5)...");

    let backend = LlamaBackend::init()?;

    let llm_model = LlamaModel::load_from_file(
        &backend,
        "models/llm.gguf",
        &LlamaModelParams::default(),
    )?;

    println!("✨ Piper-Plus listo. Sample rate: {} Hz", config.audio.sample_rate);
    Ok(AppState {
        tts_session: Arc::new(Mutex::new(tts_session)),
        rodio_player: Arc::new(rodio_player),
        config,
        llm_model,
    })
}

fn generar_respuesta_llm(
    llm_model: &LlamaModel,
    user_text: &str,
) -> std::result::Result<String, String> {
    let mut ctx = llm_model.new_context(
        &LlamaBackend::init().map_err(|e| format!("Error inicializando backend: {:?}", e))?,
        LlamaContextParams::default().with_n_ctx(Some(NonZeroU32::new(4096).unwrap())),
    ).map_err(|e| format!("Error creando contexto LLM: {:?}", e))?;

    let messages = vec![
        LlamaChatMessage::new(
            "system".into(),
            "Eres un asistente amigable que responde en español de forma clara, natural y concisa.".into(),
        ).map_err(|e| format!("Error creando mensaje: {:?}", e))?,
        LlamaChatMessage::new(
            "user".into(),
            user_text.into(),
        ).map_err(|e| format!("Error creando mensaje: {:?}", e))?,
    ];

    let prompt = llm_model.apply_chat_template(None, &messages, false)
        .map_err(|e| format!("Error aplicando chat template: {:?}", e))?;

    let tokens = llm_model.str_to_token(&prompt, AddBos::Always)
        .map_err(|e| format!("Error tokenizando: {:?}", e))?;

    if tokens.is_empty() {
        return Err("No se generaron tokens".into());
    }

    let mut batch = LlamaBatch::new(tokens.len(), 1);
    for (i, &token) in tokens.iter().enumerate() {
        batch.add(token, i as i32, &[0], i == tokens.len() - 1)
            .map_err(|e| format!("Error agregando token: {:?}", e))?;
    }
    ctx.decode(&mut batch).map_err(|e| format!("Error decodificando prompt: {:?}", e))?;

    let sampler = LlamaSampler::chain_simple([
        LlamaSampler::temp(0.7),
        LlamaSampler::top_p(0.9, 1),
        LlamaSampler::dist(42),
    ]);

    let max_tokens = 256;
    let mut generated = String::new();
    let mut pos = tokens.len() as i32;

    for _ in 0..max_tokens {
        let next = sampler.sample(&ctx, -1);
        if llm_model.is_eog_token(next) { break; }

        let mut next_batch = LlamaBatch::new(1, 1);
        next_batch.add(next, pos, &[0], true)
            .map_err(|e| format!("Error agregando token: {:?}", e))?;
        ctx.decode(&mut next_batch).map_err(|e| format!("Error decodificando: {:?}", e))?;
        pos += 1;

        if !llm_model.token_attr(next).contains(LlamaTokenAttr::Normal) { continue; }

        let piece = match llm_model.token_to_str(next, Special::Tokenize) {
            Ok(p) => p,
            Err(_) => continue,
        };
        generated.push_str(&piece);
    }

    Ok(generated
        .lines()
        .skip_while(|l| l.starts_with('@') || l.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string())
}

#[derive(Clone, Serialize)]
struct PhonemeTimelineEntry {
    phoneme: String,
    start: f64,
    end: f64,
}

#[tauri::command]
async fn enviar_pregunta(
    app: tauri::AppHandle,
    texto: String, 
    state: tauri::State<'_, Arc<Mutex<AppState>>>
) -> std::result::Result<String, String> {
    let app_state = state.lock().map_err(|_| "Error de concurrencia en el estado")?;
    let (tx_piper, rx_piper): (Sender<String>, Receiver<String>) = unbounded();

    println!("💬 Usuario dice: \"{}\"", texto);

    let tts_session = app_state.tts_session.clone();
    let rodio_player = app_state.rodio_player.clone();
    let config = app_state.config.clone();

    println!("🤔 Generando respuesta con LLM...");
    let respuesta = generar_respuesta_llm(&app_state.llm_model, &texto)?;
    println!("💬 LLM responde: \"{}\"", respuesta);

    let _ = tx_piper.send(respuesta);
    drop(app_state);

    let app_handle = app.clone();

    tokio::spawn(async move {
        let phonemizer = SpanishPhonemizer::new();

        let mut registry = PhonemizerRegistry::new();
        registry.register("es", Box::new(phonemizer));

        let encoder = PiperEncoder::new(
            config.phoneme_id_map.clone(),
            UnknownTokenMode::SkipKeepProsody,
        ).expect("PiperEncoder::new failed");

        while let Ok(frase) = rx_piper.recv() {
            if frase.trim().is_empty() { continue; }
            println!("\n=== [PIPER-PLUS] TEXTO: \"{}\" ===", frase);

            let phon = match registry.get("es") {
                Some(p) => p,
                None => { eprintln!("❌ Phonemizer no encontrado"); continue; }
            };

            let (tokens, prosody) = match phon.phonemize_with_prosody(&frase) {
                Ok(t) => t,
                Err(e) => { eprintln!("❌ Error fonemizando: {}", e); continue; }
            };

            let mut clean_tokens = Vec::with_capacity(tokens.len());
            let mut clean_prosody = Vec::with_capacity(prosody.len());
            for (t, p) in tokens.into_iter().zip(prosody.into_iter()) {
                if t == " " || t == "\u{00A1}" || t == "\u{00BF}" { continue; }
                if t == "." || t == "!" || t == "?" || t == "\u{2026}" {
                    for _ in 0..4 { clean_tokens.push(t.clone()); clean_prosody.push(p); }
                    continue;
                }
                if t == "," || t == ";" || t == ":" {
                    for _ in 0..2 { clean_tokens.push(t.clone()); clean_prosody.push(p); }
                    continue;
                }
                if t == "\u{029D}" { clean_tokens.push("j".to_string()); }
                else { clean_tokens.push(t); }
                clean_prosody.push(p);
            }
            println!("    IPA tokens (clean): {:?}", clean_tokens);

            let (phoneme_ids, prosody_features) = match encoder.encode_with_prosody(&clean_tokens, &clean_prosody) {
                Ok(result) => result,
                Err(e) => { eprintln!("❌ Error encoding: {:?}", e); continue; }
            };
            println!("    phoneme_ids (encoded): {} tokens", phoneme_ids.len());

            if phoneme_ids.is_empty() { continue; }

            let seq_len = phoneme_ids.len();
            let lid = *config.language_id_map.get("es").unwrap_or(&3);

            println!("    IDs enviadas ({}): {:?}", seq_len, phoneme_ids);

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
            if pf_flat.len() > 0 {
                let end = 30.min(pf_flat.len());
                println!("    Prosody features (first 30): {:?}", &pf_flat[..end]);
            }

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
                                let raw: Vec<f32> = muestras_audio.1.to_vec();
                                let normalized = peak_normalize(&raw);
                                let audio = trim_silence(&normalized);

                                let total_duration_s = num_muestras as f64 / config.audio.sample_rate as f64;
                                let phoneme_duration_s = total_duration_s / clean_tokens.len() as f64;

                                let timeline: Vec<PhonemeTimelineEntry> = clean_tokens.iter().enumerate().map(|(i, t)| {
                                    PhonemeTimelineEntry {
                                        phoneme: t.clone(),
                                        start: i as f64 * phoneme_duration_s,
                                        end: (i + 1) as f64 * phoneme_duration_s,
                                    }
                                }).collect();

                                let _ = app_handle.emit("tts:phonemes", &timeline);

                                let buffer = rodio::buffer::SamplesBuffer::new(
                                    NonZero::new(1).unwrap(),
                                    NonZero::new(config.audio.sample_rate).unwrap(),
                                    audio,
                                );
                                rodio_player.append(buffer);
                                println!("  ✅ Audio enviado a rodio!");
                            }
                        }
                    }
                }
                Err(e) => eprintln!("❌ Falló inferencia: {:?}", e),
            }
            println!("=== [PIPER-PLUS] FIN ===\n");
        }
    });

    Ok("TTS activo".to_string())
}

#[tauri::command]
async fn procesar_audio_whisper(muestras: Vec<f32>) -> std::result::Result<String, String> {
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
    let _ = inner_processor.insert_audio_chunk(&muestras);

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
        let llm = &estado_ia.lock().unwrap().llm_model;
        let test_input = "Escribe una frase corta en español.";
        match generar_respuesta_llm(llm, test_input) {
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
