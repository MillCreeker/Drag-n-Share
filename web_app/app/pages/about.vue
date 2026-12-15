<template>
    <main class="mx-auto max-w-3xl px-6 py-12 text-left leading-relaxed">
        <h1 class="text-4xl md:text-5xl font-bold tracking-tight text-yellow-500">
            Send files between devices – no account, no upload
        </h1>
        <p class="mt-4 text-lg text-stone-300">
            Drag-n-Share is a free web app that moves a file from one device to another straight from your browser.
            Drop a file, tell the other person the session name and a 6-digit code, and they can download it. Nothing to
            install, nobody has to sign up.
        </p>

        <div class="mt-8 flex flex-wrap gap-4">
            <NuxtLink to="/"
                class="rounded-lg bg-orange-500 px-4 py-2 font-bold text-white hover:bg-orange-700 active:bg-yellow-500">
                Share a file now
            </NuxtLink>
            <a :href="repoUrl" target="_blank" rel="noopener noreferrer"
                class="rounded-lg bg-stone-700 px-4 py-2 font-bold text-white hover:bg-stone-600 active:bg-stone-500">
                View source on GitHub
            </a>
        </div>

        <h2 class="mt-12 text-2xl font-bold text-orange-500">How it works</h2>
        <ol class="mt-4 list-decimal space-y-2 pl-6 text-stone-300">
            <li>Open Drag-n-Share and drop one or more files (or tap <em>Upload File(s)</em> on a phone).</li>
            <li>You get a session name and a 6-digit code that changes every minute.</li>
            <li>On the other device, choose <em>Join Session</em> and enter the name and the code.</li>
            <li>Pick a file in the list and download it. Both devices can add files to the same session.</li>
        </ol>

        <h2 class="mt-12 text-2xl font-bold text-orange-500">Why Drag-n-Share?</h2>
        <dl class="mt-4 space-y-6 text-stone-300">
            <div>
                <dt class="font-bold text-stone-100">Your files are not stored on a server</dt>
                <dd>
                    Files stay in the sender's browser. The server only relays encrypted pieces between the two browsers
                    while both pages are open, and keeps no copy.
                </dd>
            </div>
            <div>
                <dt class="font-bold text-stone-100">End-to-end encrypted</dt>
                <dd>
                    Every transfer uses its own key, created in the browsers (ECDH key exchange, AES-GCM encryption).
                    The keys stay in your browsers' memory, so the relay can't read your files.
                </dd>
            </div>
            <div>
                <dt class="font-bold text-stone-100">No account, no app, no email</dt>
                <dd>
                    It works in any modern browser on Windows, macOS, Linux, Android and iOS. Nothing to register,
                    nothing to install.
                </dd>
            </div>
            <div>
                <dt class="font-bold text-stone-100">Fast, also with big files</dt>
                <dd>
                    Files are sent as binary chunks directly through the relay, with many chunks in flight at once.
                    Files of a gigabyte or more are no problem on a desktop browser.
                </dd>
            </div>
            <div>
                <dt class="font-bold text-stone-100">Protected access</dt>
                <dd>
                    A 6-digit code that rotates every minute and rate limits keep strangers out. Sessions end a few
                    minutes after the last device leaves.
                </dd>
            </div>
            <div>
                <dt class="font-bold text-stone-100">Free and open source</dt>
                <dd>
                    The full source code is public on
                    <a :href="repoUrl" target="_blank" rel="noopener noreferrer"
                        class="text-orange-500 underline hover:text-yellow-500">GitHub</a>
                    under the AGPL-3.0 license, so you can check what happens to your files.
                </dd>
            </div>
        </dl>

        <h2 class="mt-12 text-2xl font-bold text-orange-500">Good to know</h2>
        <ul class="mt-4 list-disc space-y-2 pl-6 text-stone-300">
            <li>The sending device must keep its Drag-n-Share tab open until the download has finished.</li>
            <li>Folders aren't supported yet – zip them first.</li>
            <li>How large a file can be depends on the receiving device; phones manage less than desktops.</li>
        </ul>

        <h2 class="mt-12 text-2xl font-bold text-orange-500">Background</h2>
        <p class="mt-4 text-stone-300">
            Drag-n-Share began as part of my 2024 master's thesis
            (<a :href="thesisUrl" target="_blank" rel="noopener noreferrer"
                class="text-orange-500 underline hover:text-yellow-500">doi.org/10.58023/1127</a>), which covers the
            motivation and a comparison with other file-sharing tools. Keep in mind the app has changed significantly since then, and the competitor landscape might have evolved.
        </p>

        <h2 class="mt-12 text-2xl font-bold text-orange-500">Questions</h2>
        <dl class="mt-4 space-y-6 text-stone-300">
            <div>
                <dt class="font-bold text-stone-100">Is Drag-n-Share free?</dt>
                <dd>
                    Yes. If you like it, you can support it on
                    <a :href="kofiUrl" target="_blank" rel="noopener noreferrer"
                        class="text-orange-500 underline hover:text-yellow-500">Ko-fi</a>.
                </dd>
            </div>
            <div>
                <dt class="font-bold text-stone-100">Can the server see my files?</dt>
                <dd>No. Files are encrypted in the sending browser and only decrypted in the receiving browser.</dd>
            </div>
            <div>
                <dt class="font-bold text-stone-100">How is it different from cloud storage or e-mail?</dt>
                <dd>Nothing is uploaded to be stored, so there is no account, no storage quota and no copy left behind
                    once the session ends.</dd>
            </div>
        </dl>
    </main>
</template>

<script setup>
const repoUrl = 'https://github.com/MillCreeker/Drag-n-Share';
const kofiUrl = 'https://ko-fi.com/millcreeker/goal?g=0';
const thesisUrl = 'https://doi.org/10.58023/1127';
const title = 'About Drag-n-Share – free, encrypted file sharing between devices';
const description = 'Drag-n-Share sends files between devices straight from the browser: no account, no app, no server storage, end-to-end encrypted and open source.';

useSeoMeta({
    title,
    description,
    ogTitle: title,
    ogDescription: description,
    ogUrl: 'https://drag-n-share.com/about',
    twitterTitle: title,
    twitterDescription: description,
});

useHead({
    link: [{ rel: 'canonical', href: 'https://drag-n-share.com/about' }],
});
</script>