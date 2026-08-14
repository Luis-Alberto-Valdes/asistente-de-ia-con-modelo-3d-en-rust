use yamabiko_whisper::{AsrPipeline, AudioInputConfig, OnlineAsrModel, VadModel};

#[derive(Clone)]
pub struct WhisperState {
    model: OnlineAsrModel,
    vad_model: VadModel,
}

pub fn inicializar() -> std::result::Result<WhisperState, Box<dyn std::error::Error>> {
    let model = OnlineAsrModel::load("src/modelos de IA/whisper/modelo/ggml-small.bin")?;
    let vad_model = VadModel::load("src/modelos de IA/whisper/modelo/silero_vad.bin")?;

    Ok(WhisperState { model, vad_model })
}

pub async fn procesar_audio(
    estado: &WhisperState,
    muestras: Vec<f32>,
) -> std::result::Result<String, String> {
    if muestras.is_empty() { return Err("El buffer de audio está vacío".to_string()); }
    println!("🎙️ Recibidos {} bytes de audio filtrado desde React...", muestras.len() * 4);

    let processor = estado
        .model
        .create_processor_with_vad("es", &estado.vad_model)
        .map_err(|e| format!("Error al crear el procesador Whisper: {:?}", e))?;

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