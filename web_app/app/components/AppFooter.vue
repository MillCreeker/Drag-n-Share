<template>
    <footer class="py-4 text-center text-xs text-stone-400">
        <nav class="mb-1 flex justify-center gap-4" aria-label="Footer">
            <NuxtLink to="/about" class="hover:text-orange-500">About &amp; benefits</NuxtLink>
            <a href="https://github.com/MillCreeker/Drag-n-Share" target="_blank" rel="noopener noreferrer"
                class="hover:text-orange-500">Source on GitHub</a>
        </nav>
        &copy; {{ new Date().getFullYear() }} Drag-n-Share&trade;. All rights reserved.
    </footer>
</template>
