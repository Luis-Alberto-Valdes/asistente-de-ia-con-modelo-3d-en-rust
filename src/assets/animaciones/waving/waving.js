import * as THREE from 'three'
import { cargarArchivoVrma, registrarAccion, transicionarA } from '../animaciones.js'

/**
 * Carga y configura la animación de Saludo.
 */
export async function prepararWaving (loader, vrm, mixer) {
  const clip = await cargarArchivoVrma('/Waving.vrma', loader, vrm)
  if (clip) {
    const action = mixer.clipAction(clip)

    // Configuración estricta de Three.js para reproducir una sola vez
    action.setLoop(THREE.LoopOnce, 1)
    action.clampWhenFinished = true // Pausa en el último frame en vez de reiniciar
    action.timeScale = 0.7

    registrarAccion('waving', action)
  }
}

/**
 * Activa el saludo con retorno dinámico y automático al reposo.
 */
export function reproducirSaludo () {
  // Le pasamos 'idle' como tercer parámetro para que el motor nativo haga el cambio al terminar
  transicionarA('waving', 0.3, 'idle')
}
