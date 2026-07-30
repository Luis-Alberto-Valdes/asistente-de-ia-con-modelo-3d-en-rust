import { prepararIdle, reproducirReposo } from './idle/idle.js'
import { prepararWaving, reproducirSaludo } from './waving/waving.js'
import { prepararLipSync, iniciarLipSync, detenerLipSync, actualizarLipSync } from './lipsync/lipsync.js'

export const idleAnimation = {
  prepararIdle,
  reproducirReposo
}

export const wavingAnimation = {
  prepararWaving,
  reproducirSaludo
}

export const lipsyncAnimation = {
  prepararLipSync,
  iniciarLipSync,
  detenerLipSync,
  actualizarLipSync
}
