// https://nuxt.com/docs/api/configuration/nuxt-config
const siteUrl = "https://drag-n-share.com";
const siteDescription =
    "Send files from one device to another straight from your browser. No account, no app, no upload to a server: the file stays on your device and is only relayed, encrypted, while both pages are open.";

export default defineNuxtConfig({
    compatibilityDate: "2026-12-01",
    devtools: { enabled: false },
    modules: ["@nuxtjs/tailwindcss"],
    css: ["~/assets/css/tailwind.css"],
    app: {
        head: {
            htmlAttrs: { lang: "en", style: "background-color:#1c1917;color-scheme:dark" },
            title: "Drag-n-Share – Send files between devices, no account, no upload",
            meta: [
                { name: "charset", content: "utf-8" },
                { name: "viewport", content: "width=device-width, initial-scale=1" },
                { name: "description", content: siteDescription },
                { name: "theme-color", content: "#1c1917" },
                { property: "og:site_name", content: "Drag-n-Share" },
                { property: "og:type", content: "website" },
                { property: "og:title", content: "Drag-n-Share – Send files between devices, no account, no upload" },
                { property: "og:description", content: siteDescription },
                { property: "og:url", content: siteUrl },
                { name: "twitter:card", content: "summary" },
                { name: "twitter:title", content: "Drag-n-Share – Send files between devices, no account, no upload" },
                { name: "twitter:description", content: siteDescription },
            ],
            link: [
                { rel: "icon", href: "/favicon.ico" },
                { rel: "stylesheet", href: "/css/materialIcons.css" },
            ],
            script: [
                {
                    type: "application/ld+json",
                    innerHTML: JSON.stringify({
                        "@context": "https://schema.org",
                        "@type": "WebApplication",
                        name: "Drag-n-Share",
                        url: siteUrl,
                        description: siteDescription,
                        applicationCategory: "UtilitiesApplication",
                        operatingSystem: "Any (web browser)",
                        offers: { "@type": "Offer", price: "0", priceCurrency: "EUR" },
                        codeRepository: "https://github.com/MillCreeker/Drag-n-Share",
                        license: "https://www.gnu.org/licenses/agpl-3.0.html",
                    }),
                },
            ],
        },
    },    // File-change events don't cross the Windows/WSL2 bind-mount boundary, so the dev container polls.
    vite: {
        server: {
            watch: { usePolling: process.env.CHOKIDAR_USEPOLLING === "true" },
        },
    },
    runtimeConfig: {
        public: {
            apiUri: process.env.NUXT_PUBLIC_API_URI,
            wsUri: process.env.NUXT_PUBLIC_WS_URI,
            trnsUri: process.env.NUXT_PUBLIC_TRNS_URI,
        },
    },
});
