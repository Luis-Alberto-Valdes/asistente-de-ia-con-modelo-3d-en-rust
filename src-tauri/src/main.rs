// Previene que se abra la ventana negra de la consola en Windows cuando ejecutas Tauri en producción
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::io::Cursor;
use std::num::NonZero;
use std::path::Path;
use std::sync::{Arc, Mutex};
use llama_cpp_v3::{LlamaBackend, Backend, LlamaModel, LoadOptions};
use ort::session::Session;
use ort::ep::ExecutionProviderDispatch;
use crossbeam_channel::{unbounded, Sender, Receiver};
use yamabiko_whisper::{OnlineAsrModel, VadModel, AsrPipeline, AudioInputConfig};
use rodio::stream::DeviceSinkBuilder;
use rodio::Player;

// Estado global de Tauri para mantener los modelos vivos en la VRAM de tu RX 580
struct AppState {
    _backend: LlamaBackend,
    llm_model: Arc<LlamaModel>,
    tts_session: Arc<Mutex<Session>>,
    rodio_player: Arc<Player>,
}

// =========================================================================
// KOKORO PHONEMIZER: español -> IPA (espeak-ng) con fallback Spanish G2P
// =========================================================================
fn fonemizar_texto(texto: &str, _lang: &str) -> String {
    // Intentar espeak-ng primero
    let espeak_result = std::process::Command::new("espeak-ng")
        .args(["-v", "es", "--ipa", "-q", texto])
        .output();

    if let Ok(output) = espeak_result {
        if output.status.success() {
            let fonemas = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if !fonemas.is_empty() {
                return fonemas;
            }
        }
    }

    // Fallback: Spanish G2P manual
    let mut fonemas = String::new();
    let chars: Vec<char> = texto.to_lowercase().chars().collect();
    let len = chars.len();

    let mut i = 0;
    while i < len {
        let c = chars[i];
        let next = if i + 1 < len { Some(chars[i + 1]) } else { None };
        let next2 = if i + 2 < len { Some(chars[i + 2]) } else { None };

        match c {
            'a' => fonemas.push('a'),
            'b' => fonemas.push('b'),
            'c' if next == Some('e') || next == Some('i') => fonemas.push('θ'),
            'c' => fonemas.push('k'),
            'd' => fonemas.push('d'),
            'e' => fonemas.push('e'),
            'f' => fonemas.push('f'),
            'g' if next == Some('e') || next == Some('i') => fonemas.push('x'),
            'g' if next == Some('u') && next2 == Some('e') || next2 == Some('i') => {
                fonemas.push('ɡ');
                i += 1; // skip 'u'
            }
            'g' => fonemas.push('ɡ'),
            'h' => {} // silent
            'i' => fonemas.push('i'),
            'j' => fonemas.push('x'),
            'k' => fonemas.push('k'),
            'l' if next == Some('l') => {
                fonemas.push('ʎ');
                i += 1;
            }
            'l' => fonemas.push('l'),
            'm' => fonemas.push('m'),
            'n' if next == Some('ñ') => {
                // not possible in normalized text, 'ñ' is single char
                fonemas.push('ɲ');
            }
            'n' => fonemas.push('n'),
            'ñ' => fonemas.push('ɲ'),
            'o' => fonemas.push('o'),
            'p' => fonemas.push('p'),
            'q' => {
                fonemas.push('k');
                if next == Some('u') { i += 1; }
            }
            'r' if next == Some('r') => {
                fonemas.push('r');
                i += 1;
            }
            'r' => fonemas.push('ɾ'),
            's' => fonemas.push('s'),
            't' => fonemas.push('t'),
            'u' => fonemas.push('u'),
            'v' => fonemas.push('b'),
            'w' => fonemas.push('w'),
            'x' => {
                fonemas.push('ɡ');
                fonemas.push('s');
            }
            'y' => {
                // 'y' as conjunction 'y' -> /i/ or as consonant -> /ʝ/
                if i == 0 || chars[i-1] == ' ' {
                    fonemas.push('ʝ');
                } else {
                    fonemas.push('i');
                }
            }
            'z' => fonemas.push('θ'),
            'á' => { fonemas.push('ˈ'); fonemas.push('a'); }
            'é' => { fonemas.push('ˈ'); fonemas.push('e'); }
            'í' => { fonemas.push('ˈ'); fonemas.push('i'); }
            'ó' => { fonemas.push('ˈ'); fonemas.push('o'); }
            'ú' => { fonemas.push('ˈ'); fonemas.push('u'); }
            'ü' => fonemas.push('w'),
            '¡' | '!' => fonemas.push('!'),
            '¿' | '?' => fonemas.push('?'),
            ',' => fonemas.push(','),
            '.' => fonemas.push('.'),
            ';' => fonemas.push(';'),
            ':' => fonemas.push(':'),
            ' ' => fonemas.push(' '),
            _ => {} // skip unknown chars
        }
        i += 1;
    }
    fonemas
}

// Kokoro v1.0 vocabulary: IPA phoneme char -> token ID
fn id_fonema(c: char) -> Option<i64> {
    Some(match c {
        ';' => 1, ':' => 2, ',' => 3, '.' => 4, '!' => 5, '?' => 6,
        '—' => 9, '…' => 10, '"' => 11, '(' => 12, ')' => 13,
        '\u{201c}' => 14, '\u{201d}' => 15,
        ' ' => 16,
        '\u{0303}' => 17,
        '\u{02a3}' => 18, '\u{02a5}' => 19, '\u{02a6}' => 20, '\u{02a8}' => 21,
        '\u{1d5d}' => 22, '\u{ab67}' => 23,
        'A' => 24, 'I' => 25, 'O' => 31, 'Q' => 33, 'S' => 35, 'T' => 36,
        'W' => 39, 'Y' => 41,
        '\u{1d4a}' => 42,
        'a' => 43, 'b' => 44, 'c' => 45, 'd' => 46, 'e' => 47, 'f' => 48,
        'h' => 50, 'i' => 51, 'j' => 52, 'k' => 53, 'l' => 54, 'm' => 55,
        'n' => 56, 'o' => 57, 'p' => 58, 'q' => 59, 'r' => 60, 's' => 61,
        't' => 62, 'u' => 63, 'v' => 64, 'w' => 65, 'x' => 66, 'y' => 67,
        'z' => 68,
        '\u{0251}' => 69, '\u{0250}' => 70, '\u{0252}' => 71,
        '\u{00e6}' => 72,
        '\u{03b2}' => 75, '\u{0254}' => 76, '\u{0255}' => 77,
        '\u{00e7}' => 78,
        '\u{0256}' => 80, '\u{00f0}' => 81, '\u{02a4}' => 82,
        '\u{0259}' => 83,
        '\u{025a}' => 85, '\u{025b}' => 86, '\u{025c}' => 87,
        '\u{025f}' => 90, '\u{0261}' => 92,
        '\u{0265}' => 99, '\u{0268}' => 101, '\u{026a}' => 102,
        '\u{029d}' => 103,
        '\u{026f}' => 110, '\u{0270}' => 111,
        '\u{014b}' => 112, '\u{0273}' => 113, '\u{0272}' => 114, '\u{0274}' => 115,
        '\u{00f8}' => 116,
        '\u{0278}' => 118, '\u{03b8}' => 119, '\u{0153}' => 120,
        '\u{0279}' => 123, '\u{027e}' => 125, '\u{027b}' => 126,
        '\u{0280}' => 128, '\u{027d}' => 129,
        '\u{0282}' => 130, '\u{0283}' => 131, '\u{0288}' => 132, '\u{02a7}' => 133,
        '\u{028a}' => 135, '\u{028b}' => 136,
        '\u{028c}' => 138, '\u{0263}' => 139, '\u{0264}' => 140,
        '\u{03c7}' => 142,
        '\u{028e}' => 143,
        '\u{0292}' => 147, '\u{0294}' => 148,
        '\u{02c8}' => 156, '\u{02cc}' => 157, '\u{02d0}' => 158,
        '\u{02b0}' => 162, '\u{02b2}' => 164,
        '\u{2193}' => 169, '\u{2192}' => 171, '\u{2197}' => 172, '\u{2198}' => 173,
        '\u{1d7b}' => 177,
        _ => return None,
    })
}

fn tokenizar_kokoro(fonemas: &str) -> Vec<i64> {
    let mut tokens = Vec::with_capacity(fonemas.len());
    for ch in fonemas.chars() {
        if let Some(id) = id_fonema(ch) {
            tokens.push(id);
        }
    }
    tokens
}

// =========================================================================
// EXTRACTOR DE VOCES desde archivo .npz (ZIP con .npy dentro)
// =========================================================================
fn extraer_voces_desde_zip(data: &[u8]) -> Result<(Vec<f32>, Vec<String>), String> {
    use std::io::Read;

    let cursor = Cursor::new(data);
    let mut zip = zip::ZipArchive::new(cursor).map_err(|e| format!("Error abriendo ZIP: {}", e))?;

    let mut todas_las_voces = Vec::new();
    let mut nombres_voces: Vec<String> = Vec::new();

    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| format!("Error leyendo entry[{}]: {}", i, e))?;
        let name = entry.name().trim_end_matches('/').to_string();

        // Solo procesar archivos .npy
        if !name.ends_with(".npy") {
            println!("  ⏭️   Saltando entry: {} (no es .npy)", name);
            continue;
        }

        let mut buf = Vec::new();
        entry.read_to_end(&mut buf).map_err(|e| format!("Error leyendo {}: {}", name, e))?;

        // Parsear .npy
        match extraer_voces_desde_npy(&buf) {
            Ok(floats) => {
                let num_voces = floats.len() / 256;
                println!("  ✅ {}: {} voces ({} floats)", name, num_voces, floats.len());
                // Cada .npy puede contener múltiples voces (N, 256)
                // Quitar extensión .npy para usar como nombre base
                let base_name = name.strip_suffix(".npy").unwrap_or(&name).to_string();
                // Si tiene nombre "af", el autor coloca voces numeradas internamente
                for vi in 0..num_voces {
                    if num_voces > 1 {
                        nombres_voces.push(format!("{}_{}", base_name, vi));
                    } else {
                        nombres_voces.push(base_name.clone());
                    }
                }
                todas_las_voces.extend(floats);
            }
            Err(e) => {
                println!("  ⚠️  {}: error parsing: {}", name, e);
            }
        }
    }

    if todas_las_voces.is_empty() {
        return Err("No se encontraron voces en el archivo ZIP".to_string());
    }
    println!("  📋 Voces disponibles: {:?}", nombres_voces);
    Ok((todas_las_voces, nombres_voces))
}

fn extraer_voces_desde_npy(data: &[u8]) -> Result<Vec<f32>, String> {
    // Formato .npy: magic(6) + version(2) + header_len(2) + header + data
    if data.len() < 10 || data[0] != 0x93 || data[1] != b'N' || data[2] != b'U' || data[3] != b'M' {
        return Err("No es un archivo .npy válido".to_string());
    }

    let header_len = u16::from_le_bytes([data[8], data[9]]) as usize;
    let header_start = 10;
    let header_end = header_start + header_len;
    if header_end > data.len() {
        return Err("Cabecera .npy más larga que el archivo".to_string());
    }

    let datastart = header_end;
    // El header es texto ASCII tipo Python dict: "{'descr': '<f4', 'fortran_order': False, 'shape': (N, 256), }"
    let header = String::from_utf8_lossy(&data[header_start..header_end]);
    println!("  📋 NPY header: {}", header.trim());

    let raw_data = &data[datastart..];
    if raw_data.len() < 4 {
        return Err("No hay datos después de la cabecera".to_string());
    }

    // Asumimos float32 little-endian (<f4), que es el formato más común
    let total_floats = raw_data.len() / 4;
    let mut result = Vec::with_capacity(total_floats);

    let floats: &[f32] = unsafe {
        std::slice::from_raw_parts(raw_data.as_ptr() as *const f32, total_floats)
    };
    result.extend_from_slice(floats);

    // Sanitizar
    for v in &mut result {
        if !v.is_finite() {
            *v = 0.0;
        }
    }

    Ok(result)
}

fn inicializar_motores() -> Result<AppState, Box<dyn std::error::Error>> {
    println!("🔌 Configurando entorno gráfico y asignación de memoria...");
    let load_opts = LoadOptions {
        backend: Backend::Vulkan,
        app_name: "asistente",
        version: Some("0.1.0"),
        explicit_path: Some(Path::new("models/llama.dll")),
        cache_dir: None,
    };
    let backend = LlamaBackend::load(load_opts)?;

    println!("🧠 Cargando Qwen 2.5 en los 8GB de VRAM de tu RX 580...");
    let model_params = unsafe { std::mem::zeroed() }; 
    let llm_model = LlamaModel::load_from_file(&backend, "models/llm.gguf", model_params)?;

    println!("🔊 Inicializando Kokoro TTS en CPU...");
    let tts_session = Session::builder()?
        .with_execution_providers([
            ExecutionProviderDispatch::from(ort::ep::CPUExecutionProvider::default()),
        ])?
        .commit_from_file("models/kokoro-v1.0.onnx")?;

    // =========================================================================
    // DIAGNÓSTICO DE ENTRADAS/SALIDAS DEL MODELO ONNX
    // =========================================================================
    println!("\n🔍 [DIAGNÓSTICO ONNX KOKORO] Entradas del modelo:");
    for (i, input) in tts_session.inputs().iter().enumerate() {
        println!("   ➡️ [{}] nombre=\"{}\"", i, input.name());
    }
    for (i, output) in tts_session.outputs().iter().enumerate() {
        println!("   ⬅️ [{}] nombre=\"{}\"", i, output.name());
    }
    println!("===============================================================\n");

    println!("🔊 Inicializando salida de audio con rodio...");
    let rodio_sink_handle = DeviceSinkBuilder::open_default_sink()
        .map_err(|e| format!("Error al abrir dispositivo de audio: {}", e))?;
    let rodio_player = Player::connect_new(rodio_sink_handle.mixer());
    Box::leak(Box::new(rodio_sink_handle));

    println!("✨ [ÉXITO] Todos los modelos reales están residentes en memoria gráfica.");
    Ok(AppState {
        _backend: backend,
        llm_model: Arc::new(llm_model),
        tts_session: Arc::new(Mutex::new(tts_session)),
        rodio_player: Arc::new(rodio_player),
    })
}

// 2. Comando de Tauri 1: Recibe texto de React, procesa y hace el Streaming de Voz rápido hacia Kokoro
#[tauri::command]
async fn enviar_pregunta(
    texto: String, 
    state: tauri::State<'_, Arc<Mutex<AppState>>>
) -> Result<String, String> {
    let app = state.lock().map_err(|_| "Error de concurrencia en el estado")?;
    let (tx_texto, rx_texto): (Sender<String>, Receiver<String>) = unbounded();

    println!("💬 Usuario dice: {}", texto);

    // HILO ASÍNCRONO 1: Pasa el texto del usuario directamente a Kokoro
    let texto_enviar = texto.clone();
    tokio::spawn(async move {
        if !texto_enviar.trim().is_empty() {
            let _ = tx_texto.send(texto_enviar.trim().to_string());
        }
    });

    // =========================================================================
    // HILO ASÍNCRONO 2: Kokoro + rodio
    // =========================================================================
    let tts_session_shared = app.tts_session.clone();
    let rodio_player = app.rodio_player.clone();
    tokio::spawn(async move {
        println!("🔊 [KOKORO] Hilo de voz despertado. Cargando banco de voces...");
        
        let voices_bytes = match std::fs::read("models/voices-v1.0.bin") {
            Ok(bytes) => {
                println!("✅ [KOKORO] voices-v1.0.bin leído ({} bytes).", bytes.len());
                bytes
            },
            Err(e) => {
                eprintln!("❌ [KOKORO] No se encontró models/voices-v1.0.bin: {}", e);
                return;
            }
        };

        // Depurar formato del archivo
        let preview: Vec<String> = voices_bytes.iter().take(16).map(|b| format!("{:02X}", b)).collect();
        println!("📄 [KOKORO] Primeros 16 bytes: {:?}", preview);

        // Extraer voces reales del archivo (ZIP .npz o raw .npy)
        let (voces_extraidas, nombres_voces) = if voices_bytes.len() > 2 && voices_bytes[0] == b'P' && voices_bytes[1] == b'K' {
            println!("📦 [KOKORO] Archivo ZIP (.npz) detectado. Extrayendo voces...");
            extraer_voces_desde_zip(&voices_bytes).unwrap_or_else(|e| {
                eprintln!("  ❌ Error extrayendo ZIP: {}", e);
                (Vec::new(), Vec::new())
            })
        } else if voices_bytes.len() > 10 && voices_bytes[0] == 0x93 && voices_bytes[1] == b'N' {
            println!("📦 [KOKORO] Archivo .npy detectado. Extrayendo voces...");
            let floats = extraer_voces_desde_npy(&voices_bytes).unwrap_or_else(|e| {
                eprintln!("  ❌ Error extrayendo NPY: {}", e);
                Vec::new()
            });
            let total = floats.len() / 256;
            let names: Vec<String> = (0..total).map(|i| format!("voice_{}", i)).collect();
            (floats, names)
        } else {
            eprintln!("  ❌ Formato de archivo de voces no reconocido.");
            (Vec::new(), Vec::new())
        };
        let total_voces = voces_extraidas.len() / 256;
        println!("✅ [KOKORO] {} voces extraídas ({} floats c/u)", total_voces, 256);

        // Seleccionar automáticamente voz femenina en español
        let idx_voz_fija: usize = {
            // 1. Español femenino: "ef_"
            let mut idx = nombres_voces.iter().position(|n| n.starts_with("ef_"));
            // 2. Cualquier voz femenina (segunda letra = f)
            if idx.is_none() {
                idx = nombres_voces.iter().position(|n| {
                    let bytes = n.as_bytes();
                    bytes.len() >= 2 && bytes[1] == b'f'
                });
            }
            // 3. Fallback: primera voz disponible
            if idx.is_none() {
                idx = Some(0);
            }
            let final_idx = idx.unwrap();
            let voice_name = nombres_voces.get(final_idx).cloned().unwrap_or_else(|| "desconocida".to_string());
            println!("🎤 [KOKORO] Voz seleccionada: #{} \"{}\"", final_idx, voice_name);
            final_idx
        };

        println!("🔍 [KOKORO] Nombres de salidas del modelo:");
        for (i, o) in tts_session_shared.lock().unwrap().outputs().iter().enumerate() {
            println!("   ⬅️ [{}] \"{}\"", i, o.name());
        }
        drop(tts_session_shared.lock().unwrap());

        while let Ok(frase) = rx_texto.recv() {
            if frase.trim().is_empty() { continue; }
            println!("\n=== [KOKORO] FRASE RECIBIDA: \"{}\" ===", frase);

            // 1. Fonemizar texto
            let fonemas = fonemizar_texto(&frase, "es");
            println!("  [1] Fonemas IPA: \"{}\"", fonemas);

            // 2. Tokenizar
            let tokens_raw = tokenizar_kokoro(&fonemas);
            let num_tokens = tokens_raw.len();
            println!("  [2] Tokens crudos: {} tokens -> {:?}", num_tokens, tokens_raw);
            if num_tokens == 0 {
                eprintln!("  ❌ No se generaron tokens. Saltando.");
                continue;
            }

            // 3. Truncar si excede 510
            let max_content = 510;
            let tokens_truncados: Vec<i64> = if num_tokens > max_content {
                tokens_raw[..max_content].to_vec()
            } else {
                tokens_raw
            };
            let token_count = tokens_truncados.len();
            println!("  [3] Truncados: {} tokens", token_count);

            // 4. Padding [0, *tokens, 0] con tamaño variable
            let mut tokens_padded = Vec::with_capacity(token_count + 2);
            tokens_padded.push(0i64);
            tokens_padded.extend_from_slice(&tokens_truncados);
            tokens_padded.push(0i64);
            println!("  [4] Padding: {} -> shape [1, {}]", token_count, tokens_padded.len());

            // 5. Usar voz fija (femenina español seleccionada al inicio)
            let mut vector_estilo = vec![0.0f32; 256];
            if voces_extraidas.len() >= 256 {
                let start = idx_voz_fija * 256;
                vector_estilo.copy_from_slice(&voces_extraidas[start..start + 256]);
                println!("  [5] Usando voz fija #{} (256 floats)", idx_voz_fija);
            } else {
                eprintln!("  ❌ No hay voces extraídas disponibles.");
                continue;
            }

            // 6. Construir tensores
            println!("  [6] Creando tensores ONNX...");
            let array_texto = ndarray::Array::from_shape_vec([1, tokens_padded.len()], tokens_padded).unwrap();
            let array_estilo = ndarray::Array::from_shape_vec([1, 256], vector_estilo).unwrap();
            let array_speed = ndarray::Array::from_shape_vec([1], vec![1.0f32]).unwrap();
            println!("  [6] tokens shape=[1,{}] estilo shape=[1,256] speed=[1]", array_texto.shape()[1]);

            let tensor_texto = ort::value::Tensor::from_array(array_texto).unwrap();
            let tensor_estilo = ort::value::Tensor::from_array(array_estilo).unwrap();
            let tensor_speed = ort::value::Tensor::from_array(array_speed).unwrap();
            println!("  [6] Tensores creados correctamente.");

            let entradas = ort::inputs![
                "tokens" => &tensor_texto,
                "style" => &tensor_estilo,
                "speed" => &tensor_speed
            ];
            println!("  [6] ValueMap de entrada construido.");

            // 7. Ejecutar inferencia
            println!("  [7] Ejecutando inferencia en CPU...");
            if let Ok(mut tts_engine) = tts_session_shared.lock() {
                println!("  [7] Mutex adquirido. Llamando tts_engine.run()...");
                match tts_engine.run(entradas) {
                    Ok(salidas) => {
                        println!("  [7] Inferencia exitosa! {} salidas recibidas.", salidas.len());
                        for (i, (name, val)) in salidas.iter().enumerate() {
                            println!("  [7]   Salida[{}]: nombre=\"{}\" tipo={:?}", i, name, val.try_extract_tensor::<f32>().ok().map(|t| format!("f32[{}]", t.1.len())).unwrap_or_else(|| "??".into()));
                        }

                        // Buscar salida de audio (probamos "audio" y "waveform")
                        let audio_out = salidas.get("audio")
                            .or_else(|| salidas.get("waveform"))
                            .or_else(|| salidas.get("output"));
                        
                        if let Some(audio_val) = audio_out {
                            println!("  [7] Salida de audio encontrada.");

                            if let Ok(muestras_audio) = audio_val.try_extract_tensor::<f32>() {
                                let num_muestras = muestras_audio.1.len();
                                let slice = &muestras_audio.1[..num_muestras.min(10)];
                                let max_val = muestras_audio.1.iter().cloned().fold(0.0f32, f32::max);
                                let min_val = muestras_audio.1.iter().cloned().fold(0.0f32, f32::min);
                                println!("  ✅ [KOKORO] Audio generado: {} muestras f32", num_muestras);
                                println!("  ✅ [KOKORO]   Primeras 10: {:?}", slice);
                                println!("  ✅ [KOKORO]   Rango: [{:.4}, {:.4}]", min_val, max_val);

                                if num_muestras < 100 {
                                    eprintln!("  ⚠️  Audio muy corto ({} muestras). Puede ser silencio.", num_muestras);
                                }

                                let audio_samples: Vec<f32> = muestras_audio.1.to_vec();
                                let buffer = rodio::buffer::SamplesBuffer::new(
                                    NonZero::new(1).unwrap(),
                                    NonZero::new(24000).unwrap(),
                                    audio_samples,
                                );
                                println!("  ✅ [KOKORO] SamplesBuffer creado. Append a rodio...");
                                rodio_player.append(buffer);
                                println!("  ✅ [KOKORO] Audio enviado a rodio para reproducción!");
                            } else {
                                // Intentar extraer como i16 (algunos modelos exportan así)
                                if let Ok(muestras_i16) = audio_val.try_extract_tensor::<i16>() {
                                    let num_muestras = muestras_i16.1.len();
                                    println!("  [KOKORO] Audio en formato i16, {} muestras. Convirtiendo...", num_muestras);
                                    let audio_samples: Vec<f32> = muestras_i16.1.iter().map(|&s| s as f32 / 32768.0).collect();
                                    let buffer = rodio::buffer::SamplesBuffer::new(
                                        NonZero::new(1).unwrap(),
                                        NonZero::new(24000).unwrap(),
                                        audio_samples,
                                    );
                                    rodio_player.append(buffer);
                                    println!("  ✅ [KOKORO] Audio i16 convertido y enviado a rodio!");
                                } else {
                                    eprintln!("  ❌ No se pudo extraer audio como f32 ni como i16.");
                                }
                            }
                        } else {
                            eprintln!("  ❌ No se encontró salida 'audio', 'waveform' ni 'output'.");
                            eprintln!("  Salidas disponibles: {:?}", salidas.iter().map(|(n,_)| n).collect::<Vec<_>>());
                        }
                    },
                    Err(e) => {
                        eprintln!("  ❌ Falló inferencia: {:?}", e);
                    }
                }
            } else {
                eprintln!("  ❌ Bloqueo fallido del Mutex.");
            }
            println!("=== [KOKORO] FIN FRASE ===\n");
        }
    });

    Ok("Pipeline de streaming de voz inicializado...".to_string())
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
