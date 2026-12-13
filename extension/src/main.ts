import { createApp } from 'vue'
import Popup from './popup/App.vue'
import './style.css'

document.body.classList.add('popup-root')
createApp(Popup).mount('#app')
