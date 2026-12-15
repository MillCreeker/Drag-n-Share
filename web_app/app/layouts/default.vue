<template>
    <div class="relative flex min-h-screen flex-col bg-stone-900 text-stone-100">
    <header class="absolute top-4 left-8 md:left-16 lg:left-40">
        <a href="https://ko-fi.com/millcreeker/goal?g=0" target="_blank" rel="noopener noreferrer"
            title="Support Drag-n-Share on Ko-fi"
            class="flex items-center gap-1 text-sm text-stone-400 hover:text-orange-500 transition-colors">
            <i class="material-icons text-base">favorite</i>
            <span>Support</span>
        </a>
    </header>

    <div class="flex-1">
        <slot />
    </div>

    <AppFooter />
    </div>
</template>