import { cargarArchivoVrma, registrarAccion, transicionarA } from '../animaciones.js'

/**
 * Carga y configura la animación Idle en el mixer de forma aislada.
 */
export async function prepararIdle (loader, vrm, mixer) {
  const clip = await cargarArchivoVrma('/Idle.vrma', loader, vrm)
  if (clip) {
    const action = mixer.clipAction(clip)
    // El repositorio corre en bucle infinito por defecto, no requiere LoopOnce
    registrarAccion('idle', action)
  }
}

/**
 * Activa el estado de reposo de forma fluida.
 */
export function reproducirReposo () {
  transicionarA('idle', 0.5)
}
