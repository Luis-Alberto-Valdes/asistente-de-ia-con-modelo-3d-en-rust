use std::num::NonZeroU32;
use std::sync::mpsc;
use llama_cpp_4::model::LlamaChatMessage;
use llama_cpp_4::token_type::LlamaTokenAttr;
use llama_cpp_4::{
    AddBos, LlamaBackend, LlamaBatch, LlamaContext, LlamaContextParams, LlamaModel,
    LlamaModelParams, LlamaSampler, LlamaToken, Special,
};

const MODELO_PATH: &str = "src/modelos de IA/llama/modelo/qwen2.5-3b-instruct-q5_k_m.gguf";
const N_CTX_TOKENS: u32 = 8192;
const PRESUPUESTO_PROMPT: usize = N_CTX_TOKENS as usize - 1024;
const MAX_TOKENS_GENERACION: usize = 256;

struct Solicitud {
    texto: String,
    prompt_tools: String,
    guardar_historial: bool,
    respuesta: std::sync::mpsc::Sender<Result<String, String>>,
}

#[derive(Clone)]
pub struct LlamaState {
    solicitudes: mpsc::Sender<Solicitud>,
}

pub fn inicializar() -> std::result::Result<LlamaState, Box<dyn std::error::Error>> {
    println!("🤖 Cargando LLM (Qwen 2.5)...");

    let backend = LlamaBackend::init()?;
    let model = LlamaModel::load_from_file(&backend, MODELO_PATH, &LlamaModelParams::default())?;

    let (tx, rx) = mpsc::channel::<Solicitud>();
    let (ctx_listo_tx, ctx_listo_rx) = mpsc::channel::<Result<(), String>>();

    std::thread::Builder::new()
        .name("llm-worker".into())
        .spawn(move || {
            let mut ctx = match model.new_context(
                &backend,
                LlamaContextParams::default()
                    .with_n_ctx(Some(NonZeroU32::new(N_CTX_TOKENS).unwrap())),
            ) {
                Ok(ctx) => {
                    let _ = ctx_listo_tx.send(Ok(()));
                    ctx
                }
                Err(e) => {
                    let _ = ctx_listo_tx.send(Err(format!("{:?}", e)));
                    return;
                }
            };
            trabajador_llm(&model, &mut ctx, rx);
        })?;

    ctx_listo_rx
        .recv()
        .map_err(|_| "El worker del LLM murió durante el arranque".to_string())??;

    Ok(LlamaState { solicitudes: tx })
}

fn trabajador_llm(
    model: &LlamaModel,
    ctx: &mut LlamaContext<'_>,
    rx: mpsc::Receiver<Solicitud>,
) {
    let mut historial: Vec<LlamaChatMessage> = Vec::new();
    while let Ok(solicitud) = rx.recv() {
        let resultado = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            generar_y_guardar(model, ctx, &mut historial, &solicitud)
        })) {
            Ok(r) => r,
            Err(panico) => {
                eprintln!("⚠️ La solicitud LLM falló con un pánico: {:?}", panico);
                ctx.clear_kv_cache();
                Err("El motor LLM falló internamente".to_string())
            }
        };
        let _ = solicitud.respuesta.send(resultado);
    }
}

fn nuevo_mensaje(rol: &str, contenido: &str) -> Result<LlamaChatMessage, String> {
    LlamaChatMessage::new(rol.into(), contenido.to_string())
        .map_err(|e| format!("Error creando mensaje: {:?}", e))
}

fn tokenizar(model: &LlamaModel, mensajes: &[LlamaChatMessage]) -> Result<Vec<LlamaToken>, String> {
    let prompt = model
        .apply_chat_template(None, mensajes, true)
        .map_err(|e| format!("Error aplicando chat template: {:?}", e))?;
    model
        .str_to_token(&prompt, AddBos::Always)
        .map_err(|e| format!("Error tokenizando: {:?}", e))
}

fn generar_y_guardar(
    model: &LlamaModel,
    ctx: &mut LlamaContext<'_>,
    historial: &mut Vec<LlamaChatMessage>,
    solicitud: &Solicitud,
) -> Result<String, String> {
    let system_prompt = format!(
        "Eres un asistente amigable que responde en español de forma clara, natural y concisa.\n{}",
        solicitud.prompt_tools
    );

    let construir_mensajes = |hist: &[LlamaChatMessage], texto_usuario: &str| -> Result<Vec<LlamaChatMessage>, String> {
        let mut msgs: Vec<LlamaChatMessage> = Vec::with_capacity(hist.len() + 2);
        msgs.push(nuevo_mensaje("system", &system_prompt)?);
        msgs.extend(hist.iter().cloned());
        msgs.push(nuevo_mensaje("user", texto_usuario)?);
        Ok(msgs)
    };

    let mut mensajes = construir_mensajes(historial, &solicitud.texto)?;
    let mut tokens = tokenizar(model, &mensajes)?;

    while tokens.len() > PRESUPUESTO_PROMPT && historial.len() >= 2 {
        historial.remove(0);
        historial.remove(0);
        mensajes = construir_mensajes(historial, &solicitud.texto)?;
        tokens = tokenizar(model, &mensajes)?;
    }

    if tokens.len() > PRESUPUESTO_PROMPT {
        let marcador = " … [mensaje recortado]";
        let mut texto_usuario = solicitud.texto.clone();
        while tokens.len() > PRESUPUESTO_PROMPT {
            let longitud = texto_usuario.chars().count();
            if longitud <= 1 {
                return Err("El mensaje es demasiado largo incluso recortado".into());
            }
            texto_usuario = texto_usuario.chars().take(longitud / 2).collect();
            mensajes = construir_mensajes(historial, &format!("{}{}", texto_usuario, marcador))?;
            tokens = tokenizar(model, &mensajes)?;
        }
    }

    if tokens.is_empty() {
        return Err("No se generaron tokens".into());
    }

    ctx.clear_kv_cache();

    let mut batch = LlamaBatch::new(tokens.len(), 1);
    for (i, &token) in tokens.iter().enumerate() {
        batch
            .add(token, i as i32, &[0], i == tokens.len() - 1)
            .map_err(|e| format!("Error agregando token: {:?}", e))?;
    }
    ctx.decode(&mut batch)
        .map_err(|e| format!("Error decodificando prompt: {:?}", e))?;

    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u32)
        .unwrap_or(0);

    let sampler = LlamaSampler::chain_simple([
        LlamaSampler::temp(0.7),
        LlamaSampler::top_p(0.9, 1),
        LlamaSampler::dist(seed),
    ]);

    let mut generado = String::new();
    let mut pos = tokens.len() as i32;
    let mut next_batch = LlamaBatch::new(1, 1);

    for _ in 0..MAX_TOKENS_GENERACION {
        let next = sampler.sample(ctx, -1);
        if model.is_eog_token(next) {
            break;
        }

        next_batch.clear();
        next_batch
            .add(next, pos, &[0], true)
            .map_err(|e| format!("Error agregando token: {:?}", e))?;
        ctx.decode(&mut next_batch)
            .map_err(|e| format!("Error decodificando: {:?}", e))?;
        pos += 1;

        if !model.token_attr(next).contains(LlamaTokenAttr::Normal) {
            continue;
        }

        let piece = match model.token_to_str(next, Special::Tokenize) {
            Ok(p) => p,
            Err(_) => continue,
        };
        generado.push_str(&piece);
    }

    let texto_final = generado
        .lines()
        .skip_while(|l| l.starts_with('@') || l.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string();

    if solicitud.guardar_historial {
        historial.push(nuevo_mensaje("user", &solicitud.texto)?);
        historial.push(nuevo_mensaje("assistant", &texto_final)?);
    }

    Ok(texto_final)
}

pub fn generar_respuesta(
    state: &LlamaState,
    texto: &str,
    prompt_tools: &str,
    guardar_historial: bool,
) -> Result<String, String> {
    let (resp_tx, resp_rx) = std::sync::mpsc::channel();
    state
        .solicitudes
        .send(Solicitud {
            texto: texto.to_string(),
            prompt_tools: prompt_tools.to_string(),
            guardar_historial,
            respuesta: resp_tx,
        })
        .map_err(|_| "El motor LLM no está disponible".to_string())?;
    resp_rx
        .recv()
        .map_err(|_| "El motor LLM se cerró inesperadamente".to_string())?
}