# 🗓️ Plan de Desarrollo: Asistente Virtual 3D con IA Local

---

## Fase 1: El Cascarón y la Interfaz Básica
*Duración: Mes 1*

> Antes de meter IA o modelos 3D complejos, necesitas que tu programa exista como una aplicación de escritorio ejecutable.

### 🎨 Diseño del Personaje (Día 1)
- Descarga **VRoid Studio** y diseña tu avatar de anime
- Expórtalo en formato `.vrm` y guárdalo — ya tienes tu "cuerpo"

### ⚙️ Configuración de Tauri
- Inicializa tu proyecto con **Tauri** usando tu framework web favorito (React, Vue o Svelte)

### 🪟 Creación de Ventanas Nativas
Configura el archivo `tauri.conf.json` para definir dos ventanas:

| Ventana | Características |
|---------|----------------|
| **Principal del asistente** | Transparente, sin bordes, *Always on Top* activado |
| **Panel de Configuración** | Bordes normales, botones de cerrar/maximizar |

### 🎛️ Diseño de la UI de Ajustes
- Usa **Tailwind CSS** para maquetar el panel de configuración
- Crea pestañas de modelos, interruptores de permisos y sliders
- Deja los botones listos aunque aún no hagan nada

---

## Fase 2: Darle Vida al Avatar 3D
*Duración: Mes 2*

> En esta fase harás que el personaje de anime aparezca en la ventana transparente y empiece a interactuar visualmente.

### 👁️ Renderizado del Modelo
- Configura **Three.js** y la librería `@pixiv/three-vrm` en tu ventana transparente
- Carga tu archivo `.vrm` y ajusta las luces para un sombreado anime perfecto

### 🌬️ Efecto "Vivo" (Idle Animations)
- Programa funciones matemáticas simples (`Math.sin`) para simular la **respiración** del personaje
- Crea un bucle de tiempo para que **parpadee** automáticamente cada ciertos segundos

### 🖱️ Interacción con el Ratón
- Programa el código para que los ojos y el cuello del avatar sigan las coordenadas **X e Y** del cursor del usuario

---

## Fase 3: Control del Sistema y Persistencia
*Duración: Mes 3*

> Aquí conectarás la interfaz visual con las entrañas de la computadora usando **Rust**.

### 💾 Guardado de Configuración
- Escribe funciones en **Rust** para crear un archivo `config.json` en la computadora del usuario
- Cuando el usuario active un permiso en la interfaz, el frontend avisará a Rust para actualizar el JSON

### 🖥️ Comandos del Sistema
- Programa funciones nativas en Rust para abrir carpetas del explorador o ejecutar aplicaciones
- Añade una **validación** que siempre revise `config.json` para comprobar si el usuario dio permiso

---

## Fase 4: Integración del Cerebro de IA Local
*Duración: Mes 4*

> La última fase consiste en conectar los motores de IA y sincronizar todo en tiempo real.

### 🤖 Montar los Motores Locales
- Descarga los binarios compilados de **llama.cpp** y **whisper.cpp**
- Configúralos en Tauri como **Sidecars** (ejecutables secundarios ocultos)

### 🔄 El Flujo de la Palabra
- Crea el script de comunicación:
  1. El usuario **escribe o habla**
  2. El texto va al Sidecar de **llama.cpp** con tu **System Prompt**
  3. Recibe la respuesta en formato **JSON** (indica si es charla u orden de abrir carpeta)

### 👄 Sincronización de Voz y Boca
- Conecta el sistema de **texto a voz (TTS)**
- Usa la **Web Audio API** en el frontend para analizar el volumen del audio generado
- Mueve las mallas de la boca (`Preset.Aa`) del modelo de anime al ritmo de los decibelios