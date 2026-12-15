<template>

    <Head>
        <Title>Drag-n-Share | {{ sessionName }}</Title>
    </Head>

    <div class="text-center">
        <h1 class="text-5xl font-bold tracking-tight text-yellow-500 my-8"
            style="text-shadow: -1px -1px 0 black, 1px -1px 0 black, -1px 1px 0 black, 1px 1px 0 black">
            {{ sessionName }}
        </h1>
        <form @submit.prevent="joinSession">
            <input id="codeInput" type="text" name="code" placeholder="000 000" pattern="[0-9\s]{7}" inputmode="numeric"
                maxlength="7" :disabled="waitSeconds > 0"
                class="rounded-lg border-2 border-stone-600 px-0 py-2 text-2xl transition focus:outline-none focus:border-orange-500 text-center"
                v-model="formattedCode" @input="formatCode" autofocus>
        </form>
        <p v-if="waitSeconds > 0" class="mt-2 text-red-400">Too many wrong codes. Try again in {{ waitSeconds }} s.</p>
        <p v-else-if="errorMessage" class="mt-2 text-red-400">{{ errorMessage }}</p>
    </div>
</template>

<script setup>
// Sessions are private and short-lived; keep them out of search results.
useSeoMeta({ robots: 'noindex, nofollow' });

import { onMounted, onUnmounted } from 'vue';
import { useSessionJwt, apiError } from '~/utils/session';
const config = useRuntimeConfig();

let sessionName = ref('');
let formattedCode = ref('');
let code = ref('');
let errorMessage = ref('');
let waitSeconds = ref(0);
let waitTimer;

const route = useRoute();
const sessionId = route.path.split('/')[2];

const formatCode = () => {
    code.value = formattedCode.value.replace(/\D/g, '');
    errorMessage.value = '';

    if (code.value.length > 3) {
        formattedCode.value = code.value.replace(/(\d{3})(\d{1,3})/, '$1 $2');
    } else {
        formattedCode.value = code.value;
    }
};

const startWait = (seconds) => {
    waitSeconds.value = seconds;
    clearInterval(waitTimer);
    waitTimer = setInterval(() => {
        waitSeconds.value--;
        if (waitSeconds.value <= 0) clearInterval(waitTimer);
    }, 1000);
};

const joinSession = async () => {
    if (code.value.length !== 6) {
        errorMessage.value = 'The code has 6 digits.';
        return;
    }

    try {
        const data = await $fetch(`${config.public.apiUri}/access/${sessionId}`, {
            method: 'GET',
            headers: {
                Authorization: code.value
            },
            server: false
        });

        const results = JSON.parse(data);
        if (results.success) {
            useSessionJwt(sessionId).value = results.response.jwt;
            navigateTo(`/${sessionId}`);
        }
    } catch (error) {
        const { status, retryAfter } = apiError(error);
        formattedCode.value = '';
        code.value = '';
        if (status === 429) {
            startWait(retryAfter || 60);
        } else if (status === 401) {
            errorMessage.value = 'Wrong code. The code changes every minute – ask the host for the current one.';
        } else if (status === 404) {
            errorMessage.value = 'This session doesn\'t exist anymore.';
        } else {
            errorMessage.value = 'Something went wrong. Please try again.';
        }
    }
};

onMounted(async () => {
    try {
        const data = await $fetch(`${config.public.apiUri}/session/${sessionId}`, {
            method: 'GET',
            server: false
        });

        const results = JSON.parse(data);
        if (results.success) {
            sessionName.value = results.response.sessionName;
        }
    } catch (error) {
        navigateTo('/');
    }
});

onUnmounted(() => clearInterval(waitTimer));
</script>