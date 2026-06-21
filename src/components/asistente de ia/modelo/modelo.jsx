import { useEffect, useRef, useState } from 'react'
import * as THREE from 'three'
import { GLTFLoader } from 'three/examples/jsm/loaders/GLTFLoader.js'
import { VRMLoaderPlugin, VRMUtils } from '@pixiv/three-vrm'
import { configurarLoaderAnimacion, inicializarMixerCentral, obtenerMixerCentral } from '../../../assets/animaciones/animaciones.js'
import { idleAnimation, wavingAnimation } from '../../../assets/animaciones/index.js'

export default function Modelo () {
  const containerRef = useRef(null)
  const [cargado, setCargado] = useState(false)

  useEffect(() => {
    const container = containerRef.current
    const scene = new THREE.Scene()
    const timer = new THREE.Timer()

    const camera = new THREE.PerspectiveCamera(32, container.clientWidth / container.clientHeight, 0.1, 20)
    camera.position.set(0, 1.25, 2.9)
    camera.lookAt(0, 0.75, 0)

    const renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true })
    renderer.setSize(container.clientWidth, container.clientHeight)
    renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2))
    container.appendChild(renderer.domElement)

    const ambientLight = new THREE.AmbientLight(0xffffff, 0.5)
    scene.add(ambientLight)
    const directionalLight = new THREE.DirectionalLight(0xffffff, 1)
    directionalLight.position.set(0, 2, 2)
    scene.add(directionalLight)

    const resizeObserver = new window.ResizeObserver(entries => {
      const { width, height } = entries[0].contentRect
      renderer.setSize(width, height)
      camera.aspect = width / height
      camera.updateProjectionMatrix()
    })
    resizeObserver.observe(container)

    // Inicialización del cargador y registro de plugins
    const loader = new GLTFLoader()
    loader.register(plugin => new VRMLoaderPlugin(plugin))
    configurarLoaderAnimacion(loader) // El núcleo configura el cargador para animaciones .vrma

    let animationFrameId = null
    let currentVrm = null

    loader.load('/Vivi.vrm', async gltf => {
      const vrm = gltf.userData.vrm
      currentVrm = vrm
      VRMUtils.rotateVRM0(vrm)
      vrm.update(0)
      scene.add(vrm.scene)

      // Inicializar el mezclador core vinculado al modelo
      const mixer = inicializarMixerCentral(vrm)

      // Carga en paralelo absoluto de las animaciones
      await Promise.all([
        idleAnimation.prepararIdle(loader, vrm, mixer),
        wavingAnimation.prepararWaving(loader, vrm, mixer)
      ]) // Inicia en reposo para luego hacer la transición al saludo
      // SECUENCIA AUTOMÁTICA: Ejecutamos el saludo de entrada inmediatamente
      // Tu archivo waving.js ya tiene programado regresar a Idle al terminar
      setTimeout(() => {
        idleAnimation.reproducirReposo()
        wavingAnimation.reproducirSaludo()
      }
      , 500) // Pequeña demora para que el modelo se estabilice antes de la animación
      // Sincronización inicial del tiempo antes de arrancar el bucle
      timer.update(performance.now())
      vrm.update(0)
      mixer.update(0)

      // Bucle de animación optimizado
      const animate = (timestamp) => {
        animationFrameId = window.requestAnimationFrame(animate)

        timer.update(timestamp)
        // Limitar el delta previene tirones visuales en webviews de Tauri a 144Hz+
        const delta = Math.min(timer.getDelta(), 0.1)

        // Actualiza físicas de ropa/cabello del VRM
        if (currentVrm) currentVrm.update(delta)

        // Actualiza el movimiento de la animación activa a través del mixer central
        const mixerCentral = obtenerMixerCentral()
        if (mixerCentral) mixerCentral.update(delta)

        renderer.render(scene, camera)
      }

      setCargado(true)
      animate(performance.now())
    })

    // Limpieza estricta de memoria al desmontar el componente en React
    return () => {
      if (animationFrameId) window.cancelAnimationFrame(animationFrameId)
      resizeObserver.disconnect()
      renderer.dispose()
      if (container && container.contains(renderer.domElement)) {
        container.removeChild(renderer.domElement)
      }
    }
  }, [])

  return (
    <div style={{ position: 'relative', width: '100%', height: '95vh', opacity: cargado ? 1 : 0, transition: 'opacity 0.6s ease-in' }}>
      {/* Contenedor del Canvas sin botonera */}
      <div
        ref={containerRef}
        className='modelo'
        style={{
          width: '100%',
          height: '95vh',
          opacity: cargado ? 1 : 0,
          transition: 'opacity 0.3s ease-in'
        }}
      />
    </div>
  )
}
