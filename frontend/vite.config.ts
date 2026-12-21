import path from "path"
import { readFileSync, readdirSync, realpathSync } from 'node:fs'
import { execFileSync } from 'node:child_process'
import { defineConfig, loadEnv, searchForWorkspaceRoot } from 'vite'
import react, { reactCompilerPreset } from '@vitejs/plugin-react'
import babel from '@rolldown/plugin-babel'
import tailwindcss from '@tailwindcss/vite'

export default defineConfig(({ mode, command }) => {
  const env = loadEnv(mode, process.cwd(), '')
  const proxyTarget = process.env.VITE_PROXY_TARGET ?? env.VITE_PROXY_TARGET ?? 'http://localhost:3000'
  // A remote https target (local UI against DEV) checks Origin on the refresh cookie and the
  // WebSocket, so the proxy presents the target's own origin.
  const proxyHeaders = proxyTarget.startsWith('https://') ? { origin: new URL(proxyTarget).origin } : undefined
  const buildTimestamp = process.env.VITE_BUILD_TIMESTAMP || env.VITE_BUILD_TIMESTAMP || new Date().toISOString()
  let buildNumber = process.env.VITE_BUILD_NUMBER || env.VITE_BUILD_NUMBER
  if (!buildNumber) {
    try {
      const revision = execFileSync('git', ['rev-parse', '--short=12', 'HEAD'], {
        cwd: import.meta.dirname,
        encoding: 'utf8',
        stdio: ['ignore', 'pipe', 'ignore'],
      }).trim()
      buildNumber = `${command === 'serve' ? 'local' : mode}-sha-${revision}`
    } catch {
      // Source archives have no Git metadata; deployers supply the build ID.
      buildNumber = command === 'serve' ? 'local' : 'unversioned'
    }
  }

  if (mode.startsWith('mobile') && !env.VITE_API_BASE_URL && !process.env.VITE_API_BASE_URL) {
    throw new Error(
      'VITE_API_BASE_URL is required for mobile builds because packaged assets cannot use the Vite API proxy.',
    )
  }

  return {
    // Parallel QA/dev servers must not replace each other's optimized modules.
    cacheDir: process.env.VITE_CACHE_DIR || 'node_modules/.vite',
    plugins: [
      react(),
      babel({
        parallel: true,
        // Keep node_modules excluded (default when `exclude` is omitted) and also
        // skip pure static translation/copy tables that contain no JSX or React hooks.
        exclude: [
          /[\\/]node_modules[\\/]/,
          /[\\/]src[\\/]lib[\\/]i18n[\\/](?:de|ru)\.ts$/,
          /[\\/]src[\\/]lib[\\/]i18n[\\/]catalogs[\\/]/,
          /[\\/]src[\\/]pages[\\/]patient-lead[\\/]lead-request-text\.ts$/,
          /[\\/]src[\\/]pages[\\/]payer-link[\\/]payer-link-text\.ts$/,
          /[\\/]src[\\/]lib[\\/]notification-copy\.ts$/,
        ],
        presets: [reactCompilerPreset()],
      }),
      tailwindcss(),
      {
        name: 'pdf-preview-resources',
        generateBundle() {
          const root = path.resolve(import.meta.dirname, 'node_modules/pdfjs-dist')
          const { version } = JSON.parse(readFileSync(path.join(root, 'package.json'), 'utf8'))
          // Keep fonts, character maps and image decoders local, alongside the
          // matching PDF.js worker. No document data goes to a public viewer.
          for (const directory of ['cmaps', 'standard_fonts', 'wasm', 'iccs']) {
            for (const file of readdirSync(path.join(root, directory))) {
              this.emitFile({
                type: 'asset',
                fileName: `pdfjs/${version}/${directory}/${file}`,
                source: readFileSync(path.join(root, directory, file)),
              })
            }
          }
        },
      },
    ],
    // The imaging viewer's loader starts its decoder as a module worker next to its
    // own file, so it must stay out of the dev pre-bundle. Everything it imports is listed
    // instead: the dev server then hands the loader the same single copy of each library
    // the viewer uses, and converts the CommonJS ones.
    worker: { format: 'es' as const },
    optimizeDeps: {
      exclude: ['@cornerstonejs/dicom-image-loader'],
      include: [
        'dicom-parser',
        '@cornerstonejs/core',
        '@cornerstonejs/tools',
        '@cornerstonejs/core > @cornerstonejs/metadata',
        '@cornerstonejs/core > @cornerstonejs/utils',
        '@cornerstonejs/core > loglevel',
        '@cornerstonejs/core > comlink',
        '@cornerstonejs/core > gl-matrix',
        '@cornerstonejs/dicom-image-loader > pako',
        '@cornerstonejs/dicom-image-loader > @cornerstonejs/jpeg-lossless-decoder-js',
        '@cornerstonejs/dicom-image-loader > @cornerstonejs/codec-charls/decodewasmjs',
        '@cornerstonejs/dicom-image-loader > @cornerstonejs/codec-libjpeg-turbo-8bit/decodewasmjs',
        '@cornerstonejs/dicom-image-loader > @cornerstonejs/codec-libjxl/decodewasmjs',
        '@cornerstonejs/dicom-image-loader > @cornerstonejs/codec-openjpeg/decodewasmjs',
        '@cornerstonejs/dicom-image-loader > @cornerstonejs/codec-openjph/wasmjs',
      ],
    },
    define: {
      'import.meta.env.VITE_BUILD_NUMBER': JSON.stringify(buildNumber),
      'import.meta.env.VITE_BUILD_TIMESTAMP': JSON.stringify(buildTimestamp),
    },
    server: {
      host: "0.0.0.0",
      fs: {
        // Worktrees can share node_modules through a junction. Font URLs use
        // its real path, which must be served alongside the workspace itself.
        allow: [
          searchForWorkspaceRoot(import.meta.dirname),
          realpathSync(path.resolve(import.meta.dirname, 'node_modules')),
        ],
      },
      proxy: {
        '/api': {
          target: proxyTarget,
          changeOrigin: true,
          ws: true,
          ...(proxyHeaders ? { headers: proxyHeaders } : {}),
        },
        '/auth': {
          target: proxyTarget,
          changeOrigin: true,
          ...(proxyHeaders ? { headers: proxyHeaders } : {}),
        },
        // Local LiveKit server (WSL); Caddy strips the same prefix on DEV.
        '/livekit/rtc': {
          target: 'http://localhost:7880',
          changeOrigin: true,
          ws: true,
          rewrite: (requestPath) => requestPath.replace(/^\/livekit/, ''),
        },
      },
    },
    build: {
      rolldownOptions: {
        output: {
          codeSplitting: {
            groups: [
              // Keep translated domain tables cacheable separately from the UI shell.
              ...['de', 'ru'].map((lang) => ({
                name: 'catalog-' + lang,
                test: (id: string) => id.includes('/i18n/catalogs/') && id.endsWith('.' + lang + '.ts'),
                priority: 30,
              })),
              {
                name: 'vendor-react',
                test: /[\\/]node_modules[\\/](?:react|react-dom|scheduler|react-router|react-router-dom)[\\/]/,
                priority: 40,
              },
              // Everything the first screen needs anyway, in one file instead of
              // some thirty small ones. Pages loaded later keep their own chunks.
              { name: 'app-shell', tags: ['$initial'], priority: 20 },
            ],
          },
        },
      },
    },
    resolve: {
      alias: {
        "@": path.resolve(import.meta.dirname, "./src"),
      },
    },
  }
})
