import tailwindcss from '@tailwindcss/vite';
import { tanstackStart } from '@tanstack/react-start/plugin/vite';
import react from '@vitejs/plugin-react';
import { fumadocsMdx } from 'fumadocs-mdx/vite';
import { defineConfig, type Plugin } from 'vite';

// @tanstack/start-static-server-functions fetches the data of a page from
// /__tsr/, without the base path, so moving between pages would fail on
// GitHub Pages. This adds the base; it fails the build if the package changes.
function staticDataUnderBase(): Plugin {
  const call = 'return fetch(url, {';
  return {
    name: 'static-data-under-base',
    transform(code, id) {
      if (!id.includes('staticFunctionMiddleware.js')) return;
      if (!code.includes(call)) this.error(`"${call}" is gone; check if this plugin is still needed`);
      return {
        code: code.replace(call, "return fetch(import.meta.env.BASE_URL.replace(/\\/$/, '') + url, {"),
        map: null,
      };
    },
  };
}

// GitHub Pages serves the site under /coris/, as plain files: every page is
// rendered to HTML at build time and there is no server.
export default defineConfig({
  base: '/coris/',
  // The icons are the app's own, in ../assets.
  server: { port: 3000, fs: { allow: ['..'] } },
  plugins: [
    fumadocsMdx(),
    tailwindcss(),
    tanstackStart({
      prerender: { enabled: true, crawlLinks: true, failOnError: true },
      pages: [{ path: '/' }, { path: '/docs' }, { path: '/api/search' }],
    }),
    react(),
    staticDataUnderBase(),
  ],
  resolve: { tsconfigPaths: true },
});
