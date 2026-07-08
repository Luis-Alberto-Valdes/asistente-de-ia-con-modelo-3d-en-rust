# Voces disponibles en Kokoro

Extraído de `models/voices-v1.0.bin` (archivo npz con 52 voces).

## Convención de nombres

`LLg_nombre` donde:
- **LL**: código de idioma (2 letras)
- **g**: género (`f` = femenino, `m` = masculino)
- **nombre**: nombre distintivo de la voz

---

## 🇪🇸 Español (`e`)

| Voz | Género | Uso |
|-----|--------|-----|
| `ef_dora` | Femenino | Única voz femenina en español |
| `em_alex` | Masculino | |
| `em_santa` | Masculino | Voz navideña |

## 🇺🇸 Inglés Americano (`a`)

| Voz | Género |
|-----|--------|
| `af_alloy` | Femenino |
| `af_aoede` | Femenino |
| `af_bella` | Femenino |
| `af_heart` | Femenino |
| `af_jessica` | Femenino |
| `af_kore` | Femenino |
| `af_nicole` | Femenino |
| `af_nova` | Femenino |
| `af_river` | Femenino |
| `af_sarah` | Femenino |
| `af_sky` | Femenino |
| `am_adam` | Masculino |
| `am_echo` | Masculino |
| `am_eric` | Masculino |
| `am_fenrir` | Masculino |
| `am_liam` | Masculino |
| `am_michael` | Masculino |
| `am_onyx` | Masculino |
| `am_puck` | Masculino |
| `am_santa` | Masculino |

## 🇬🇧 Inglés Británico (`b`)

| Voz | Género |
|-----|--------|
| `bf_alice` | Femenino |
| `bf_emma` | Femenino |
| `bf_isabella` | Femenino |
| `bf_lily` | Femenino |
| `bm_daniel` | Masculino |
| `bm_fable` | Masculino |
| `bm_george` | Masculino |
| `bm_lewis` | Masculino |

## 🇫🇷 Francés (`f`)

| Voz | Género |
|-----|--------|
| `ff_siwis` | Femenino |

## 🇮🇳 Hindi (`h`)

| Voz | Género |
|-----|--------|
| `hf_alpha` | Femenino |
| `hf_beta` | Femenino |
| `hm_omega` | Masculino |
| `hm_psi` | Masculino |

## 🇮🇹 Italiano (`i`)

| Voz | Género |
|-----|--------|
| `if_sara` | Femenino |
| `im_nicola` | Masculino |

## 🇯🇵 Japonés (`j`)

| Voz | Género |
|-----|--------|
| `jf_alpha` | Femenino |
| `jf_gongitsune` | Femenino |
| `jf_nezumi` | Femenino |
| `jf_tebukuro` | Femenino |
| `jm_kumo` | Masculino |

## 🇧🇷 Portugués Brasileño (`p`)

| Voz | Género |
|-----|--------|
| `pf_dora` | Femenino |
| `pm_alex` | Masculino |
| `pm_santa` | Masculino |

## 🇨🇳 Chino Mandarín (`z`)

| Voz | Género |
|-----|--------|
| `zf_xiaobei` | Femenino |
| `zf_xiaoni` | Femenino |
| `zf_xiaoxiao` | Femenino |
| `zf_xiaoyi` | Femenino |
| `zm_yunjian` | Masculino |
| `zm_yunxi` | Masculino |
| `zm_yunxia` | Masculino |
| `zm_yunyang` | Masculino |

---

## Cómo cambiar la voz en el código

En `src-tauri/src/main.rs`, la selección automática busca en este orden:
1. Prefijo `ef_` (español femenino) → `ef_dora`
2. Prefijo `e` (español cualquier género)
3. Voces femeninas genéricas (`af`, `bf`, `ff`, etc.)
4. Primera voz disponible (fallback)

Para usar una voz específica, edita el bloque de selección y asigna `idx_voz_fija` manualmente según el índice de `nombres_voces`.
