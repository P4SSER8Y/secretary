import { defineConfig, loadEnv } from 'vite';
import vue from '@vitejs/plugin-vue';
import { resolve } from 'path';

// https://vitejs.dev/config/
export default defineConfig(({ mode }) => {
    const env = loadEnv(mode, process.cwd(), '');
    return {
        plugins: [vue()],
        build: {
            outDir: 'dist',
            emptyOutDir: true,
            copyPublicDir: true,
            // 生产构建的压缩/混淆（esbuild 会压掉空白与局部变量名）+ CSS 压缩 +
            // 文件名内容哈希（assets/xxx-<hash>.js 可长缓存）。其余入口同样受益。
            minify: 'esbuild',
            cssMinify: true,
            rollupOptions: {
                input: {
                    // 导航页：项目根 html → dist/index.html，服务在 "/"（P5 风格首页）
                    index: resolve(__dirname, 'index.html'),
                    album: resolve(__dirname, 'album/index.html'),
                    inbox: resolve(__dirname, 'inbox/index.html'),
                    kindle: resolve(__dirname, 'kindle/debug/index.html'),
                    kindleConsole: resolve(__dirname, 'kindle/console/index.html'),
                    meme: resolve(__dirname, 'meme/index.html'),
                    recipe: resolve(__dirname, 'recipe/index.html'),
                    gate: resolve(__dirname, 'gate/index.html'),
                    chore: resolve(__dirname, 'chore/index.html'),
                    stream: resolve(__dirname, 'stream/index.html'),
                },
            },
        },
        resolve: {
            alias: {
                '@': resolve(__dirname, 'src'),
            },
        },
        server: {
            host: true,
            proxy: {
                '/album/api': {
                    target: env.VITE_PROXY_ALBUM_API,
                    changeOrigin: true,
                },
                '/inbox/api': {
                    target: env.VITE_PROXY_INBOX_API,
                    changeOrigin: true,
                },
                '/meme/i': {
                    target: env.VITE_PROXY_MEME_API,
                    secure: false,
                    changeOrigin: true,
                },
                '/recipe/api': {
                    target: env.VITE_PROXY_RECIPE_API || 'http://127.0.0.1:8000',
                    changeOrigin: true,
                },
                '/gate/api': {
                    target: 'http://127.0.0.1:8000',
                    changeOrigin: true,
                },
                '/stream/api': {
                    target: 'http://127.0.0.1:8000',
                    changeOrigin: true,
                },
            },
        },
    };
});
