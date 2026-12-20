# Asistente de IA con Modelo 3D

Asistente virtual de escritorio con un avatar 3D (VRM) que escucha tu voz, responde hablando y puede ejecutar acciones en tu PC, como abrir carpetas o buscar algo en la web. Todo funciona **en local** con modelos de IA: Whisper (voz a texto), Qwen 2.5 (LLM) y Piper-Plus (texto a voz).

Está hecho con **Tauri 2** (Rust), **React**, **Three.js** y **`@pixiv/three-vrm`**.

---

## ¿Qué necesitas para correrlo?

- **Node.js** 18+ y npm
- **Rust** y Cargo
- **Prerrequisitos de Tauri 2** (en Windows: WebView2 y Build Tools de Visual Studio con C++)
- **GPU con soporte Vulkan** (para el LLM)
- **Micrófono** y dispositivo de audio de salida
- **Piper-Plus**: el proyecto usa la librería local `piper-plus-g2p`, referenciada en `src-tauri/Cargo.toml` como `../../piper/piper-plus/src/rust/piper-plus-g2p`. Debes tener `piper-plus` en la carpeta hermana `piper/`, un nivel por encima de la raíz del repositorio.
- Los **modelos de IA** no están incluidos en el repositorio; hay que descargarlos y colocarlos en las rutas indicadas abajo.

---

## ¿Dónde colocar los modelos de IA?

Las rutas son relativas a `src-tauri/` (el directorio desde donde se ejecuta la app con `npm run tauri dev`):

| Modelo | Ruta |
|--------|------|
| LLM — Qwen 2.5 3B Instruct (Q5_K_M, `.gguf`) | `src-tauri/src/modelos de IA/llama/modelo/qwen2.5-3b-instruct-q5_k_m.gguf` |
| Whisper — `ggml-small.bin` | `src-tauri/src/modelos de IA/whisper/modelo/ggml-small.bin` |
| Detección de voz — `silero_vad.bin` | `src-tauri/src/modelos de IA/whisper/modelo/silero_vad.bin` |
| Piper-Plus — modelo ONNX | `src-tauri/src/modelos de IA/piper/modelo/piper-multi-lang.onnx` |
| Piper-Plus — configuración | `src-tauri/src/modelos de IA/piper/modelo/piper-multi-lang-config.json` |

Y los archivos del avatar (carpeta pública de Vite, `public/`):

| Archivo | Ruta |
|---------|------|
| Modelo 3D | `public/Vivi.vrm` |
| Animación de reposo | `public/Idle.vrma` |
| Animación de saludo | `public/Waving.vrma` |

---

## ¿Cómo ejecutarlo?

```bash
git clone https://github.com/Luis-Alberto-Valdes/asistente-de-ia-con-modelo-3d-en-rust.git
cd asistente-de-ia-con-modelo-3d-en-rust
npm install
npm run tauri dev
```

Al arrancar se abren la ventana del avatar y el panel de configuración. En la pestaña **Configuración**, mantén presionado el botón para hablar, di algo y suéltalo: el asistente transcribe lo que dijiste, genera una respuesta, la dice en voz alta y mueve la boca del avatar.

> Para personalizar qué carpetas puede abrir el asistente, edita `src-tauri/src/tools/abrir carpeta/mapa_carpetas.json`. Las voces disponibles de Piper-Plus están en `voces-disponibles.md`.
