import { Link } from 'react-router-dom'
import './header.css'

export default function Header () {
  return (
    <header className='header'>
      <ul className='header_panel'>
        <li className='header_panel_item'><Link to='/configuracion/permisos'>Permisos</Link></li>
        <li className='header_panel_item'><Link to='/configuracion/configuracion'>Configuracion</Link></li>
      </ul>
    </header>
  )
}
