import React, { useState, useRef } from 'react'
import { invoke } from '@tauri-apps/api/core'

function App () {
  const [transcripcion, setTranscripcion] = useState('')
  const [asistenteEstado, setAsistenteEstado] = useState('Listo para conversar')
  const [grabando, setGrabando] = useState(false)

  const mediaRecorderRef = useRef(null)
  const audioChunksRef = useRef([])

  // NOTA: La reproducción de audio ahora se realiza directamente desde Rust
  // mediante la librería rodio en el dispositivo predeterminado del sistema.

  // =========================================================================
  // CAPTURA DEL MICRÓFONO (VOZ USUARIO ➡️ WHISPER STT)
  // =========================================================================
  const iniciarGrabacion = async () => {
    audioChunksRef.current = []
    setAsistenteEstado('Escuchando...')
    setTranscripcion('Grabando tu voz...')

    try {
      // Captura el micrófono aplicando cancelación de eco y supresión de ruido por software
      const stream = await navigator.mediaDevices.getUserMedia({
        audio: {
          echoCancellation: true,
          noiseSuppression: true,
          autoGainControl: true
        }
      })

      const RecorderClass = typeof window !== 'undefined' ? window.MediaRecorder : null
      if (!RecorderClass) {
        throw new Error('MediaRecorder not supported in this environment')
      }
      const mediaRecorder = new RecorderClass(stream)
      mediaRecorderRef.current = mediaRecorder

      mediaRecorder.ondataavailable = (event) => {
        if (event.data.size > 0) {
          audioChunksRef.current.push(event.data)
        }
      }

      mediaRecorder.onstop = async () => {
        setAsistenteEstado('Procesando voz...')
        setTranscripcion('Filtrando y remuestreando a 16kHz...')

        // Unimos los fragmentos grabados en un único archivo Blob
        const audioBlob = new Blob(audioChunksRef.current)
        const arrayBuffer = await audioBlob.arrayBuffer()

        // Remuestreamos exactamente a 16000Hz (Requisito estricto del motor Whisper)
        const audioCtx = new (window.AudioContext || window.webkitAudioContext)({ sampleRate: 16000 })
        const audioBuffer = await audioCtx.decodeAudioData(arrayBuffer)

        // Extraemos las muestras del canal 0 (Monocanal crudo Float32 PCM)
        const muestrasFloat32 = audioBuffer.getChannelData(0)

        // Convertimos el Float32Array en un Array indexado normal de JavaScript para Serde/Rust
        // (Tauri 2.11 no serializa Float32Array como array JSON: lo envía como objeto con índices y serde falla)
        const arrayMuestras = Array.from(muestrasFloat32)

        try {
          // 1. Encuela el audio crudo en el pipeline FIFO de Rust (whisper → LLM → piper)
          //    El invoke responde cuando piper terminó de hablar la frase completa.
          const textoTranscrito = await invoke('procesar_audio_whisper', { muestras: arrayMuestras })
          setTranscripcion(textoTranscrito)

          if (textoTranscrito.trim().length > 0) {
            setAsistenteEstado('Listo para conversar')
          } else {
            setAsistenteEstado('Listo para conversar')
            setTranscripcion('No se entendió ninguna palabra. Inténtalo de nuevo.')
          }
        } catch (err) {
          console.error('Error en el pipeline de IA en Rust:', err)
          setAsistenteEstado('Error en el backend')
          setTranscripcion('Fallo al comunicar con los modelos locales de la GPU.')
        }
      }

      mediaRecorder.start()
      setGrabando(true)
    } catch (err) {
      console.error('Error al acceder al micrófono de Windows:', err)
      setAsistenteEstado('Micrófono inaccesible')
      setTranscripcion('Comprueba los permisos de tu dispositivo de sonido.')
    }
  }

  const detenerGrabacion = () => {
    if (mediaRecorderRef.current && grabando) {
      mediaRecorderRef.current.stop()
      // Apaga físicamente el hardware del micrófono para que el led indicador se apague
      mediaRecorderRef.current.stream.getTracks().forEach((track) => track.stop())
      setGrabando(false)
    }
  }

  return (
    <div style={{
      padding: '40px',
      fontFamily: '-apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif',
      textAlign: 'center',
      color: '#333'
    }}
    >
      <h2>Asistente de Ultra-Baja Latencia E2E</h2>
      <p style={{ color: '#666' }}>Hardware Activo: <strong>Intel i3-4160 (CPU) + AMD RX 580 (GPU)</strong></p>

      <div style={{
        margin: '20px auto',
        maxWidth: '500px',
        minHeight: '40px',
        padding: '15px',
        background: '#f8f9fa',
        border: '1px solid #e9ecef',
        borderRadius: '8px'
      }}
      >
        <p style={{ margin: '0 0 5px 0', fontSize: '12px', color: '#999', textTransform: 'uppercase' }}>Estado del Sistema</p>
        <strong style={{ color: '#0070f3' }}>{asistenteEstado}</strong>
      </div>

      <div style={{
        margin: '20px auto',
        maxWidth: '500px',
        minHeight: '80px',
        padding: '15px',
        background: '#ffffff',
        border: '1px solid #dee2e6',
        borderRadius: '8px',
        textAlign: 'left'
      }}
      >
        <p style={{ margin: '0 0 5px 0', fontSize: '12px', color: '#999', textTransform: 'uppercase' }}>Lo que Whisper entendió</p>
        <p style={{ margin: 0, fontSize: '15px', lineHeight: '1.4' }}>{transcripcion || 'Mantén presionado el botón de abajo y habla...'}</p>
      </div>

      <button
        onMouseDown={iniciarGrabacion}
        onMouseUp={detenerGrabacion}
        style={{
          padding: '16px 32px',
          fontSize: '16px',
          fontWeight: 'bold',
          backgroundColor: grabando ? '#ea4335' : '#0070f3',
          color: '#fff',
          border: 'none',
          borderRadius: '50px',
          boxShadow: grabando ? '0 0 15px rgba(234,67,53,0.4)' : '0 4px 10px rgba(0,112,243,0.3)',
          cursor: 'pointer',
          userSelect: 'none',
          transition: 'all 0.2s ease'
        }}
      >
        {grabando ? '🛑 SUELTA PARA RESPONDER' : '🎙️ MANTÉN PRESIONADO PARA HABLAR'}
      </button>
    </div>
  )
}

export default App
