Análisis del pipeline de IA (Whisper → LLM → Piper)
🐛 Bugs concretos
1. Whisper recarga el modelo en CADA transcripción (whisper/mod.rs:7-16)
OnlineAsrModel::load y VadModel::load se llaman por cada petición de audio. ggml-small.bin pesa ~466MB y cargarlo toma varios segundos. Es el problema más grave de rendimiento de todo el pipeline. Debe cargarse UNA vez en AppState (como piper/llama), y llamar a un reset() del pipeline en vez de recrearlo.
2. LLM: backend y contexto recreados en cada pregunta (llama/mod.rs:29-31)
- LlamaBackend::init() se llama dentro de generar_respuesta → un backend nuevo (hilos + init de dispositivo Vulkan) por cada pregunta. El backend creado en inicializar() se descarta sin guardarse.
- new_context() con n_ctx=4096 se crea y destruye por cada llamada → reserva temporal de la KV cache entera (potencialmente ~1-2 GB) y latencia de varios segundos por pregunta. Guarda un LlamaContext persistente en el estado (o un pool).
3. Batch nuevo por token generado (llama/mod.rs:86)
LlamaBatch::new(1, 1) dentro del bucle de generación, por cada token de salida. Crea y destruye una asignación por token. Reutiliza un solo batch.
4. TTS: no se corta el audio anterior (piper/mod.rs:251)
rodio_player.append(buffer) encola la nueva voz detrás de la anterior. Si el usuario pregunta dos veces seguidas, las respuestas se acumulan y se solapan. Llama a rodio_player.stop() (o sink.clear()) antes de append.
5. Percent-encoding incorrecto (busqueda web/mod.rs:21)
format!("%{:02X}", c as u32) codifica el codepoint Unicode, no los bytes UTF-8. "ñandú" produce %F1and%FA en vez de %C3%B1and%C3%BA. Usa el crate percent-encoding o urlencoding.
6. Comandos async con trabajo pesado síncrono (main.rs:36-47, whisper/mod.rs)
enviar_pregunta y procesar_audio_whisper son async pero bloquean un worker del runtime de tokio durante segundos (inferencia LLM, carga de modelos). La inferencia del LLM debe ir en tokio::task::spawn_blocking, y el lock de Mutex<AppState> debe soltarse antes (clona lo que necesites, ya lo haces, pero el lock cubre todo el generar_respuesta, serializando llamadas concurrentes).
7. recv() bloqueante dentro de tarea async (piper/mod.rs:133)
rx_piper.recv() bloquea un worker de tokio. Usa recv_async() (feature async de crossbeam-channel) o canal de tokio.
8. EOF/JSON del ToolCall sin parsing robusto (main.rs:50)
Si el LLM envuelve el JSON en json ...  o añade texto alrededor, from_str falla silenciosamente y se trata como conversación normal. Extrae el JSON entre llaves {...} primero.
⚠️ Puntos de robustez
- unwrap()/expect() en código de producción: piper/mod.rs:131 (expect("PiperEncoder::new failed")), piper/mod.rs:221 (tts_session.lock().unwrap()), main.rs:94 (estado_ia.lock().unwrap()). Un mutex envenenado mata la tarea tokio silenciosamente. Usa map_err/match como haces en el resto.
- División por cero (piper/mod.rs:234): clean_tokens.len() — hoy imposible por los guards, pero riscoso; opcional max(1).
- Sample rate de Whisper (whisper/mod.rs:14): AudioInputConfig::new(16000, 1) asume 16 kHz mono. Si React envía las muestras del micrófono a 48 kHz (típico), la transcripción sale distorsionada. Verifica el resample en el frontend.
🩸 Fugas de memoria
- Box::leak en piper (piper/mod.rs:104): fuga intencional para mantener vivo el DeviceSink. Es pragmático (probablemente no es Send, no puede ir en el estado), pero quedaría mejor documentado con un comentario explicando el porqué, para que nadie lo "arregle" rompiendo el audio.
- Llamada Box::leak + tarea-spawn-por-pregunta: no fuga, pero el diseño "un canal y un run_tts_pipeline por pregunta" fuerza a reconstruir SpanishPhonemizer, PhonemizerRegistry y PiperEncoder en cada respuesta.
🔁 Código redundante
- inicializar() del LLM descarta el LlamaBackend que acaba de crear (el modelo lo conserva por Arc, pero el init fue en vano).
- drop(app_state) manual en main.rs:61 — innecesario.
- construir_prompt_tools, cargar_mapa, cargar_tools: lectura de archivos en cada llamada (3 lecturas de disco por pregunta). Cachea con OnceLock o en el estado.
- PiperConfig.clone() con el phoneme_id_map completo en cada comando (main.rs:43) — envuélvelo en Arc<PiperConfig>.
- Vegetal: normalizar() hace destino.to_string() por carácter; usa resultado.replace(origen, destino.into())... no: usa map de chars o unicode-normalization para descomponer tildes (más simple y cubre 'á' con NFD).
- print!/println! de depuración por todas partes — contradice la regla del AGENTS.md ("no bloat").
- url_escape reinventa percent-encoding con un bug incluido (punto 5).
💡 Mejoras de arquitectura sugeridas
1. Whisper → cargar modelos una vez en AppState; exponer un pipeline reutilizable.
2. LLM → backend + contexto persistentes en el estado; si quieres concurrencia, un pool de contextos con semáforo.
3. TTS → un único run_tts_pipeline persistente arrancado en tauri::Builder::setup(), con un tokio::mpsc::UnboundedSender en los comandos. Elimina: tarea-spawn por pregunta, reconstrucción del encoder/registry, recv() bloqueante y el solapamiento de audio.
4. buscar_web ya tienes reqwest en deps... podría hacer la búsqueda de verdad y devolver resultados en vez de solo abrir el navegador.
5. enviar_pregunta debería poder devolver la respuesta del LLM al frontend (evento emit con el texto) además del flag "TTS activo", que hoy es lo único que recibe la UI.
📋 Resumen
Severidad	Hallazgo
🔴 Crítico	Whisper recarga ~466MB de modelo por cada audio
🔴 Crítico	LLM crea backend + contexto (KV de 4096) por cada pregunta
🟠 Alto	Tareas async bloqueando workers de tokio (LLM y Whisper)
🟠 Alto	Audio TTS acumulado sin stop() → voces solapadas
🟠 Alto	unwrap()/expect() en tareas async → pánico silencioso
🟡 Medio	Percent-encoding Unicode roto en búsqueda web
🟡 Medio	Box::leak del sink de rodio (aceptable pero sin documentar)
🟡 Medio	I/O de archivos en cada llamada (tools.json, mapa, config)
🟢 Bajo	LlamaBatch por token, clones innecesarios, drop manual, debug prints