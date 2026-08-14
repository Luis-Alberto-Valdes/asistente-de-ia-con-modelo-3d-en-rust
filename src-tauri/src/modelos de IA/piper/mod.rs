use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::num::NonZero;
use ort::session::Session;
use ort::ep::ExecutionProviderDispatch;
use crossbeam_channel::Receiver;
use rodio::stream::DeviceSinkBuilder;
use rodio::Player;
use serde::{Deserialize, Serialize};
use piper_plus_g2p::{PhonemizerRegistry, PiperEncoder, UnknownTokenMode};
use piper_plus_g2p::spanish::SpanishPhonemizer;
use tauri::Emitter;

#[derive(Deserialize, Clone)]
pub struct PiperConfig {
    pub phoneme_id_map: HashMap<String, Vec<i64>>,
    pub inference: InferenceConfig,
    pub language_id_map: HashMap<String, i64>,
    pub audio: AudioConfig,
}

#[derive(Deserialize, Clone)]
pub struct InferenceConfig {
    pub noise_scale: f64,
    pub length_scale: f64,
    pub noise_w: f64,
}

#[derive(Deserialize, Clone)]
pub struct AudioConfig {
    pub sample_rate: u32,
}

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

#[derive(Clone, Serialize)]
pub struct PhonemeTimelineEntry {
    pub phoneme: String,
    pub start: f64,
    pub end: f64,
}

pub fn cargar_config() -> std::result::Result<PiperConfig, Box<dyn std::error::Error>> {
    let config_str = std::fs::read_to_string("src/modelos de IA/piper/modelo/piper-multi-lang-config.json")?;
    let config: PiperConfig = serde_json::from_str(&config_str)?;
    Ok(config)
}

pub struct PiperState {
    pub session: Arc<Mutex<Session>>,
    pub player: Arc<Player>,
    pub config: PiperConfig,
}

pub fn inicializar() -> std::result::Result<PiperState, Box<dyn std::error::Error>> {
    let config = cargar_config()?;

    println!("🔊 Cargando modelo Piper-Plus ONNX...");
    let tts_session = Session::builder()?
        .with_execution_providers([
            ExecutionProviderDispatch::from(ort::ep::CPUExecutionProvider::default()),
        ])?
        .commit_from_file("src/modelos de IA/piper/modelo/piper-multi-lang.onnx")?;

    println!("🔊 Inicializando salida de audio con rodio...");
    let rodio_sink_handle = DeviceSinkBuilder::open_default_sink()
        .map_err(|e| format!("Error al abrir dispositivo de audio: {}", e))?;
    let rodio_player = Player::connect_new(rodio_sink_handle.mixer());
    Box::leak(Box::new(rodio_sink_handle));

    println!("✨ Piper-Plus listo. Sample rate: {} Hz", config.audio.sample_rate);
    Ok(PiperState {
        session: Arc::new(Mutex::new(tts_session)),
        player: Arc::new(rodio_player),
        config,
    })
}

pub async fn run_tts_pipeline(
    rx_piper: Receiver<String>,
    tts_session: Arc<Mutex<Session>>,
    rodio_player: Arc<Player>,
    config: PiperConfig,
    app_handle: tauri::AppHandle,
) {
    use ndarray::Array;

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
}
