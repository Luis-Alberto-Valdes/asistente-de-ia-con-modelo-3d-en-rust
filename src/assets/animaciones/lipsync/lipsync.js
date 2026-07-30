let vrmRef = null
let cronoActivo = false
let timeline = []
let inicioTimestamp = 0
const suave = { aa: 0, ee: 0, ih: 0, oh: 0, ou: 0 }

const MAPA_FONEMA_A_VISEMA = {
  a: { aa: 0.8 },
  e: { ee: 0.8 },
  i: { ih: 0.8 },
  o: { oh: 0.7 },
  u: { ou: 0.7 },
  b: {},
  d: {},
  f: { ou: 0.2 },
  g: {},
  k: {},
  l: { ih: 0.2 },
  m: {},
  n: {},
  p: {},
  r: { oh: 0.2 },
  s: { ih: 0.2 },
  t: {},
  x: {},
  j: { ih: 0.3 },
  w: { ou: 0.4 },
  tʃ: { ih: 0.2 },
  dʒ: {},
  ɲ: {},
  ʎ: {},
  ɾ: {},
  '': {},
  '.': {},
  ',': {},
  '!': {},
  '?': {},
  '…': {},
  ';': {},
  ':': {}
}

function fonemaAVisema (fonema) {
  return MAPA_FONEMA_A_VISEMA[fonema] || {}
}

export function prepararLipSync (vrm) {
  vrmRef = vrm
  cronoActivo = false
  timeline = []
  for (const k of Object.keys(suave)) suave[k] = 0
}

export function iniciarLipSync (lineaTemporal) {
  timeline = lineaTemporal
  inicioTimestamp = performance.now()
  cronoActivo = true
}

export function detenerLipSync () {
  cronoActivo = false
  timeline = []
  for (const k of Object.keys(suave)) suave[k] = 0
  if (vrmRef?.expressionManager) {
    vrmRef.expressionManager.setValue('aa', 0)
    vrmRef.expressionManager.setValue('ee', 0)
    vrmRef.expressionManager.setValue('ih', 0)
    vrmRef.expressionManager.setValue('oh', 0)
    vrmRef.expressionManager.setValue('ou', 0)
  }
}

export function actualizarLipSync (delta) {
  if (!cronoActivo || !vrmRef?.expressionManager || timeline.length === 0) return

  const elapsed = (performance.now() - inicioTimestamp) / 1000
  const ultimo = timeline[timeline.length - 1]

  if (elapsed >= ultimo.end) {
    detenerLipSync()
    return
  }

  let objetivo = { aa: 0, ee: 0, ih: 0, oh: 0, ou: 0 }
  for (const entry of timeline) {
    if (elapsed >= entry.start && elapsed < entry.end) {
      objetivo = fonemaAVisema(entry.phoneme)
      break
    }
  }

  const RATE = 25
  const lerp = 1 - Math.exp(-RATE * delta)
  for (const key of ['aa', 'ee', 'ih', 'oh', 'ou']) {
    suave[key] += ((objetivo[key] || 0) - suave[key]) * lerp
    vrmRef.expressionManager.setValue(key, suave[key])
  }
}
