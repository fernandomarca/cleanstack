import { mkdirSync, unlinkSync, writeFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

import inertia from '@inertiajs/vite';
import tailwindcss from '@tailwindcss/vite';
import react from '@vitejs/plugin-react';
import { defineConfig, lazyPlugins } from 'vite-plus';

const root = dirname(fileURLToPath(import.meta.url));

// The Laravel for Rust reference gets this from `laravel-vite-plugin`: while
// the dev server runs, `public/hot` names its origin, and the Axum shell
// points the browser at it (client, React refresh, entry) instead of the
// production build. The file goes away with the dev server. No Echo and no
// SSR here yet — realtime and SSR are phase 4 (see `resources/js/app.tsx`).
function hotFile() {
    const hot = resolve(root, 'public/hot');
    const remove = () => {
        try {
            unlinkSync(hot);
        } catch {
            // Already gone: the shell falls back to the build either way.
        }
    };
    return {
        name: 'axum-hot-file',
        apply: 'serve' as const,
        configureServer(server: {
            httpServer: { once: (event: string, listener: () => void) => void; address: () => unknown } | null;
        }) {
            server.httpServer?.once('listening', () => {
                const address = server.httpServer?.address();
                if (address && typeof address === 'object' && 'port' in address) {
                    mkdirSync(dirname(hot), { recursive: true });
                    writeFileSync(hot, `http://localhost:${String(address.port)}`);
                }
            });
            server.httpServer?.once('close', remove);
            process.once('SIGINT', remove);
            process.once('SIGTERM', remove);
        },
    };
}

export default defineConfig({
    lint: {
        ignorePatterns: ['public/**', 'target/**'],
        options: { denyWarnings: true, typeAware: true, typeCheck: true },
    },
    fmt: {
        printWidth: 120,
        tabWidth: 4,
        singleQuote: true,
        // Rust manifests are `cargo fmt`'s, not the frontend formatter's.
        ignorePatterns: ['**/*.md', '**/Cargo.toml', '**/Cargo.lock'],
    },
    // The Axum edge serves the build under `/build` (see `http::assets`), the
    // way Laravel serves `public/build`: hashed files beside the manifest
    // whose hash is the Inertia asset version.
    base: '/build/',
    // `public/` is served by the Axum edge itself (the favicon, the build);
    // Vite must not copy it into the build it writes inside it.
    publicDir: false,
    resolve: {
        alias: {
            '@': resolve(root, 'resources/js'),
        },
    },
    build: {
        outDir: 'public/build',
        emptyOutDir: true,
        manifest: true,
        rollupOptions: {
            input: 'resources/js/app.tsx',
        },
    },
    plugins: lazyPlugins(() => [hotFile(), inertia(), react(), tailwindcss()]),
    server: {
        host: 'localhost',
        // Cargo writes to target/: it is not a change to the frontend.
        watch: { ignored: ['**/target/**'] },
    },
});
