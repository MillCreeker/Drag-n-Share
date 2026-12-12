<template>

    <Head>
        <Title>Drag-n-Share | {{ sessionName }}</Title>
    </Head>

    <div class="text-center">
        <div v-if="isExpired" class="mt-16">
            <h1 class="text-4xl font-bold tracking-tight text-yellow-500"
                style="text-shadow: -1px -1px 0 black, 1px -1px 0 black, -1px 1px 0 black, 1px 1px 0 black">
                This session has ended
            </h1>
            <p class="mt-4">It was deleted by the host or expired after a few minutes without anyone on the page.</p>
            <NuxtLink to="/">
                <button
                    class="mt-8 p-2 rounded-lg text-white font-bold tracking-wide bg-gray-500 hover:bg-gray-700 active:bg-gray-900">
                    Fly Back
                </button>
            </NuxtLink>
        </div>

        <div v-else-if="sessionName !== ''">
            <DropArea :cbRefresh="loadFiles">
                <div class="relative mt-4">
                    <h1 v-if="!isEditing" class="text-5xl font-bold tracking-tight text-yellow-500"
                        :class="{ 'cursor-pointer': isHost }"
                        style="text-shadow: -1px -1px 0 black, 1px -1px 0 black, -1px 1px 0 black, 1px 1px 0 black"
                        :title="isHost ? 'Click to rename' : ''" @click="startEditing">{{ sessionName }}</h1>
                    <form v-else @submit.prevent="updateSessionName">
                        <input type="text" maxlength="32"
                            class="p-2 rounded-lg text-white font-bold tracking-wide bg-yellow-500 transition duration-150 ease-in-out"
                            autofocus style="width: min-content;" v-model="editedName" @blur="isEditing = false" />
                    </form>
                    <p v-if="renameError" class="mt-2 text-red-600">{{ renameError }}</p>

                    <button
                        class="absolute top-0 right-0 p-2 rounded-lg text-white font-bold tracking-wide bg-gray-500 hover:bg-gray-700 active:bg-gray-900"
                        @click="loadData">
                        <i class="material-icons">refresh</i>
                    </button>
                </div>

                <div v-if="isHost" class="mt-2">
                    <p class="text-3xl tracking-widest font-medium text-orange-500"
                        style="text-shadow: -1px -1px 0 black, 1px -1px 0 black, -1px 1px 0 black, 1px 1px 0 black">
                        {{ formattedCode }}
                    </p>
                    <div class="flex items-center justify-center gap-2 mt-1 text-sm text-gray-600">
                        <span>New code in {{ codeExpiresIn }} s</span>
                        <button class="flex items-center hover:text-orange-500" title="New code now" @click="rotateCode">
                            <i class="material-icons text-base">autorenew</i>
                        </button>
                    </div>
                    <p v-if="forcedCodeRotations > 0" class="mt-1 text-sm text-red-600">
                        Someone entered too many wrong codes, so the code was replaced
                        ({{ forcedCodeRotations }}×).
                    </p>
                </div>

                <UploadButton :cbRefresh="loadFiles" class="mt-8 mb-16" />

                <div v-if="files.length !== 0">
                    <ul class="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3">
                        <li v-for="file in files" :key="file.name" class="m-2">
                            <File :filename="file.name" :size="file.size" :isOwner="file.isOwner" :cbRefresh="loadFiles"
                                :cbDownload="downloadFile" :totalChunks="file.totalChunks || 0"
                                :currChunk="file.currChunk || 0" :isFullyDownloaded="file.isFullyDownloaded || false" />
                        </li>
                    </ul>
                </div>

                <button v-if="isHost"
                    class="mt-4 p-2 rounded-lg text-white font-bold tracking-wide bg-red-500 hover:bg-red-700 active:bg-red-900"
                    @click="deleteSession">
                    Delete Session
                </button>
            </DropArea>
        </div>
    </div>
</template>

<script setup>
import { onUnmounted } from 'vue';
import { getFiles } from '~/utils/api';
import { trnsRegister, trnsRequestFile, trnsWsHandleMessage } from '~/utils/transmittor';
import { deleteEntriesWithPrefix } from '~/utils/utils';
import { useSessionJwt, useHostSession, authHeader, forgetSession, apiError } from '~/utils/session';
import DropArea from '../components/DropArea.vue';
import UploadButton from '../components/UploadButton.vue';
const config = useRuntimeConfig();
const route = useRoute();

const KEEP_ALIVE_MS = 60 * 1000;

const sessionId = route.params.sessionId;
const jwtCookie = useSessionJwt(sessionId);

let sessionName = ref('');
let editedName = ref('');
let accessCode = ref('');
let codeExpiresIn = ref(0);
let forcedCodeRotations = ref(0);
let isHost = ref(false);
let isEditing = ref(false);
let isExpired = ref(false);
let renameError = ref('');
let files = ref([]);

const formattedCode = computed(() => `${accessCode.value.substr(0, 3)} ${accessCode.value.substr(3)}`);

let socket;
let closeSocket = false;
let keepAliveTimer;
let countdownTimer;

const endSession = () => {
    isExpired.value = true;
    closeSocket = true;
    socket?.close();
    clearInterval(keepAliveTimer);
    clearInterval(countdownTimer);
    forgetSession(sessionId);
    deleteEntriesWithPrefix(`${sessionId}/`);
};

/** Handles errors of session calls; returns true if the session is gone. */
const handleSessionError = (error) => {
    const { status } = apiError(error);
    if (status === 404 || status === 401) {
        endSession();
        return true;
    }
    console.error(error);
    return false;
};

const applyCode = (response) => {
    accessCode.value = response.accessCode;
    codeExpiresIn.value = response.codeExpiresIn;
};

const loadHostSession = async () => {
    const data = await $fetch(`${config.public.apiUri}/session`, {
        headers: authHeader(sessionId),
        server: false
    });
    const response = JSON.parse(data).response;
    if (response.sessionId !== sessionId) throw { status: 401 };

    sessionName.value = response.sessionName;
    forcedCodeRotations.value = response.forcedCodeRotations || 0;
    applyCode(response);
    isHost.value = true;
    useHostSession().value = sessionId;
};

const loadGuestSession = async () => {
    const data = await $fetch(`${config.public.apiUri}/session/${sessionId}`, { server: false });
    sessionName.value = JSON.parse(data).response.sessionName;
    isHost.value = false;
};

const loadFiles = async () => {
    const respFiles = await getFiles(sessionId);

    files.value = respFiles.map(file => {
        const existing = files.value.find(f => f.name === file.name) || {};
        return {
            ...existing,
            name: file.name,
            size: file.size,
            isOwner: file.is_owner,
        };
    });
};

const loadData = async () => {
    if (!jwtCookie.value) {
        navigateTo(`/join/${sessionId}`);
        return false;
    }

    try {
        try {
            await loadHostSession();
        } catch (error) {
            // 401 = not the host (or token invalid); guests load the public metadata.
            if (apiError(error).status === 404) throw error;
            await loadGuestSession();
        }
        await loadFiles();
        return true;
    } catch (error) {
        handleSessionError(error);
        return false;
    }
};

// Keeps the session alive while the page is open (S-2) and renews the JWT (A-6).
const keepAlive = async () => {
    try {
        const data = await $fetch(`${config.public.apiUri}/session/${sessionId}/keepalive`, {
            method: 'POST',
            headers: authHeader(sessionId),
            server: false
        });
        jwtCookie.value = JSON.parse(data).response.jwt;
    } catch (error) {
        handleSessionError(error);
    }
};

const tickCountdown = async () => {
    if (!isHost.value) return;
    codeExpiresIn.value--;
    if (codeExpiresIn.value <= 0) {
        try {
            await loadHostSession();
        } catch (error) {
            handleSessionError(error);
        }
    }
};

const rotateCode = async () => {
    try {
        const data = await $fetch(`${config.public.apiUri}/session/${sessionId}/code`, {
            method: 'POST',
            headers: authHeader(sessionId),
            server: false
        });
        applyCode(JSON.parse(data).response);
    } catch (error) {
        handleSessionError(error);
    }
};

const connectToWebSocket = async () => {
    socket = new WebSocket(`${config.public.wsUri}/session/${sessionId}`);

    socket.onopen = () => {
        console.log('Connected to WebSocket');
        trnsRegister(socket);
    };

    socket.onmessage = async (event) => {
        const message = JSON.parse(event.data);
        await trnsWsHandleMessage(socket, message);
        handleFileProgress(message);
    };

    socket.onclose = () => {
        console.log('Disconnected from WebSocket');

        if (closeSocket) return;
        setTimeout(connectToWebSocket, 100);
    };

    socket.onerror = (error) => {
        console.error('WebSocket error:', error);
    };
};

const startEditing = () => {
    if (!isHost.value) return;
    editedName.value = sessionName.value;
    renameError.value = '';
    isEditing.value = true;
};

const updateSessionName = async () => {
    const name = editedName.value.trim();
    isEditing.value = false;
    if (name === sessionName.value) return;

    try {
        const data = await $fetch(`${config.public.apiUri}/session/${sessionId}`, {
            method: 'PUT',
            headers: authHeader(sessionId),
            body: { name },
            server: false
        });
        sessionName.value = JSON.parse(data).response.sessionName;
        renameError.value = '';
    } catch (error) {
        const { status, message } = apiError(error);
        if (status === 409 || status === 400) {
            renameError.value = status === 409 ? `"${name}" is already in use.` : `Invalid name: ${message}.`;
        } else {
            handleSessionError(error);
        }
    }
};

const deleteSession = async () => {
    if (!confirm('Are you sure you want to delete this session?')) {
        return;
    }

    try {
        await $fetch(`${config.public.apiUri}/session/${sessionId}`, {
            method: 'DELETE',
            headers: authHeader(sessionId),
            server: false
        });
        endSession();
        navigateTo('/');
    } catch (error) {
        handleSessionError(error);
    }
};

const downloadFile = async (filename) => {
    await trnsRequestFile(socket, filename);
};

const handleFileProgress = async (message) => {
    const requestId = message.request_id;
    const data = message.data;

    const fileName = useCookie(requestId).value;
    if (fileName === undefined) return;

    const file = files.value.find(file => file.name === fileName);
    if (!file) return;

    switch (message.command) {
        case 'add-chunk':
            if (data.is_last_chunk) {
                file.currChunk = file.totalChunks;
                file.isFullyDownloaded = true;
                return;
            }

            file.isFullyDownloaded = false;
            file.currChunk = data.chunk_nr;
            break;
        case 'prepare-for-file-transfer':
            file.totalChunks = data.amount_of_chunks;
            break;
    }
};

onMounted(async () => {
    if (!(await loadData())) return;
    await connectToWebSocket();
    keepAliveTimer = setInterval(keepAlive, KEEP_ALIVE_MS);
    countdownTimer = setInterval(tickCountdown, 1000);
});

onUnmounted(() => {
    closeSocket = true;
    socket?.close();
    clearInterval(keepAliveTimer);
    clearInterval(countdownTimer);
});
</script>