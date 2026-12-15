import {resolve} from 'node:path';
import react from '@vitejs/plugin-react';
import {defineConfig} from 'vite';
export default defineConfig({
  plugins:[react()],
  base:'/',
  build:{
    outDir:resolve('../offline-dist'),
    emptyOutDir:false,
    target:'es2022',
    rolldownOptions:{input:resolve('offline-notice.fixture.html')},
  },
});
