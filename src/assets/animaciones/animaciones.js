import * as THREE from 'three'
import { GLTFLoader } from 'three/examples/jsm/loaders/GLTFLoader.js'
import { VRMAnimationLoaderPlugin, createVRMAnimationClip } from '@pixiv/three-vrm-animation'

// Estado interno global del sistema de animaciones
let mixerCentral = null
const accionesRegistradas = {}
let animacionActiva = null

// Guarda la referencia de la función que escucha el final de la animación activa
let listenerFinishedActivo = null

/**
 * Registra el plugin de animación en el GLTFLoader compartido.
 */
export function configurarLoaderAnimacion (loader) {
  loader.register(plugin => new VRMAnimationLoaderPlugin(plugin))
}

/**
 * Función genérica y compartida para cargar CUALQUIER archivo .vrma
 */
export function cargarArchivoVrma (url, loader, vrm) {
  return new Promise((resolve) => {
    loader.load(url, (gltf) => {
      const vrmAnimation = gltf.userData.vrmAnimations?.[0]
      if (vrmAnimation) {
        const clip = createVRMAnimationClip(vrmAnimation, vrm)
        resolve(clip)
      } else {
        resolve(null)
      }
    }, undefined, () => resolve(null))
  })
}

/**
 * Inicializa el mixer central para el modelo VRM.
 */
export function inicializarMixerCentral (vrm) {
  if (mixerCentral && listenerFinishedActivo) {
    mixerCentral.removeEventListener('finished', listenerFinishedActivo)
  }
  mixerCentral = new THREE.AnimationMixer(vrm.scene)
  animacionActiva = null
  listenerFinishedActivo = null

  for (const propiedad in accionesRegistradas) {
    delete accionesRegistradas[propiedad]
  }
  return mixerCentral
}

/**
 * Registra una acción configurada en el sistema central.
 */
export function registrarAccion (nombre, action) {
  accionesRegistradas[nombre] = action
}

/**
 * Realiza una transición suave (Crossfade) hacia cualquier animación registrada.
 * Permite definir una animación de retorno de forma dinámica al finalizar.
 */
export function transicionarA (nombreNuevaAnimacion, duracion = 0.5, nombreAnimacionSiguiente = null) {
  const accionActual = accionesRegistradas[animacionActiva]
  const siguienteAccion = accionesRegistradas[nombreNuevaAnimacion]

  // Validaciones de seguridad de Three.js
  if (!mixerCentral || !siguienteAccion || animacionActiva === nombreNuevaAnimacion) return

  // 1. LIMPIEZA: Si había un evento de finalización programado anteriormente, lo destruimos
  if (listenerFinishedActivo) {
    mixerCentral.removeEventListener('finished', listenerFinishedActivo)
    listenerFinishedActivo = null
  }

  // Actualizamos el estado de la animación activa
  animacionActiva = nombreNuevaAnimacion

  // Forzar estados limpios de Three.js para evitar congelamientos por 'clampWhenFinished' previo
  siguienteAccion.enabled = true
  siguienteAccion.paused = false
  siguienteAccion.setEffectiveWeight(1.0)
  siguienteAccion.setEffectiveTimeScale(siguienteAccion.timeScale || 1.0)
  siguienteAccion.reset()
  siguienteAccion.play()

  // Ejecución del Crossfade nativo
  if (accionActual) {
    accionActual.crossFadeTo(siguienteAccion, duracion, false)
  }

  // 2. ORQUESTACIÓN DINÁMICA: Si se solicitó encadenar una animación al terminar
  if (nombreAnimacionSiguiente && accionesRegistradas[nombreAnimacionSiguiente]) {
    // Creamos un listener dinámico que compara las instancias exactas del objeto en Three.js
    listenerFinishedActivo = (e) => {
      if (e.action === siguienteAccion) {
        // Ejecuta de forma recursiva y limpia la siguiente animación usando la misma duración
        transicionarA(nombreAnimacionSiguiente, duracion)
      }
    }

    // Acoplamos el escuchador al mixer central
    mixerCentral.addEventListener('finished', listenerFinishedActivo)
  }
}

// Exportamos el mixer para que el bucle de renderizado lo actualice externamente
export function obtenerMixerCentral () {
  return mixerCentral
}
