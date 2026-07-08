import React from 'react'
import ReactDOM from 'react-dom/client'
import { createHashRouter, RouterProvider } from 'react-router-dom'
import Panel from './ventanas/panel de configuracion/panel'
import Asistente from './ventanas/asistente/asistente'
import Permisos from './components/panel de configuracion/permisos/permisos'
import Configuracion from './components/panel de configuracion/configuracion/configuracion'
import AsistenteVoz from './components/panel de configuracion/prueba'

const router = createHashRouter([
  {
    path: '/configuracion',
    element: <Panel />,
    children: [
      { index: true, element: <Permisos /> },
      { path: 'permisos', element: <Permisos /> },
      { path: 'configuracion', element: <AsistenteVoz /> }
    ],
  },
  { path: '/avatar', element: <Asistente /> },
])

ReactDOM.createRoot(document.getElementById('root')).render(
  <RouterProvider router={router} />
)
