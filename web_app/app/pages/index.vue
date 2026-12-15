<template>
    <div>
        <DropArea createSessionBeforeUpload="true">
            <div class="h-[10vh]" />

            <UploadButton :createSessionBeforeUpload="true" />

            <p>or</p>

            <HoverButton @click="toggleSessionNameInput" :class="showSessionNameInput ? 'scale-0' : 'scale-1'">
                Join Session
            </HoverButton>

            <form action="submit" @submit.prevent="joinSession">
                <input id="sessionInput" type="text" name="session-name" placeholder="Session Name"
                    class="rounded-lg border-2 border-stone-600 p-2 text-lg transition duration-150 ease-in-out focus:outline-none focus:border-yellow-500"
                    v-model="sessionName" :class="showSessionNameInput ? 'scale-1' : 'scale-0'"
                    @blur="toggleSessionNameInput"></input>
            </form>
            <p v-if="joinError" class="mt-2 text-red-400">{{ joinError }}</p>

            <div class="h-[40vh] md:h-[30vh] lg:h-[30vh]" />
        </DropArea>
    </div>
</template>

<script setup>
import { getIdForSessionName } from '~/utils/api';
import { useSessionJwt, useHostSession, forgetSession } from '~/utils/session';
import UploadButton from '../components/UploadButton.vue';
import { onMounted } from 'vue';
const config = useRuntimeConfig();

let sessionName = ref('');
let showSessionNameInput = ref(false);
let joinError = ref('');

// A returning host goes back to their session, as long as it still exists (S-3: resume via JWT).
const redirectIfHost = async () => {
    const hostSession = useHostSession();
    const sessionId = hostSession.value;
    if (!sessionId || !useSessionJwt(sessionId).value) return;

    try {
        const data = await $fetch(`${config.public.apiUri}/session`, {
            headers: { Authorization: `Bearer ${useSessionJwt(sessionId).value}` },
            server: false
        });
        if (JSON.parse(data).success) {
            navigateTo(`/${sessionId}`);
        }
    } catch (_) {
        forgetSession(sessionId);
    }
};

const toggleSessionNameInput = () => {
    showSessionNameInput.value = !showSessionNameInput.value;
    const sessionInput = document.getElementById('sessionInput');
    sessionInput.focus();
};

const joinSession = async () => {
    sessionName.value = sessionName.value.trim();
    joinError.value = '';
    if (!sessionName.value) return;

    try {
        const sessionId = await getIdForSessionName(sessionName.value);
        navigateTo(`/join/${sessionId}`);
    } catch (_) {
        joinError.value = `There is no session called "${sessionName.value}".`;
    }
};

onMounted(async () => {
    await redirectIfHost();
});
</script>