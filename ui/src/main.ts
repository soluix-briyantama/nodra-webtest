import './lib/tokens.css';
import './lib/icons.css';
import './lib/styles.css';
import './lib/editor.css';
import './lib/table.css';
import './lib/forced-colors.css';

import { mount } from 'svelte';
import App from './App.svelte';

const target = document.getElementById('app');
if (!target) throw new Error('missing #app');
export default mount(App, { target });
