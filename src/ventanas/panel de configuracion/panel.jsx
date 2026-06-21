import { Outlet } from 'react-router-dom'
import './panel.css'
import Header from '../../components/panel de configuracion/header/header'

export default function Panel () {
  return (
    <main className='panel-container'>
      <Header />
      <Outlet />
    </main>
  )
}
