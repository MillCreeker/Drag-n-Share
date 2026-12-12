import { nextTick } from "vue";
import { storeFile, deleteEntry } from "./utils";
import { useSessionJwt, useHostSession, authHeader, apiError } from "./session";

export async function createSession(files) {
    const config = useRuntimeConfig();

    let results;
    try {
        const res = await $fetch(`${config.public.apiUri}/session`, {
            method: "POST",
            server: false
        });
        results = JSON.parse(res);
    } catch (error) {
        const { status, retryAfter } = apiError(error);
        if (status === 429) {
            const minutes = Math.max(1, Math.ceil(retryAfter / 60));
            alert(`Too many new sessions from your network. Please try again in ${minutes} minute(s).`);
        } else {
            console.error(error);
        }
        return;
    }

    if (!results.success) return;

    const response = results.response;
    useSessionJwt(response.sessionId).value = response.jwt;
    useHostSession().value = response.sessionId;

    if (files) {
        await nextTick(); // ensure cookie is assigned
        await uploadFiles(files, response.sessionId);
    }

    navigateTo(`/${response.sessionId}`);
}

export async function getIdForSessionName(sessionName) {
    const config = useRuntimeConfig();

    const res = await $fetch(`${config.public.apiUri}/idForName/${encodeURIComponent(sessionName)}`, {
        server: false
    });

    const results = JSON.parse(res);

    if (!results.success) throw 'unsuccessful';

    const response = results.response;
    return response.sessionId;
}

export async function uploadFiles(files, sessionId) {
    const config = useRuntimeConfig();

    const body = files.map(f => {
        return {
            name: f.name,
            size: f.size
        };
    });

    try {
        await $fetch(`${config.public.apiUri}/files/${sessionId}`, {
            method: 'POST',
            headers: authHeader(sessionId),
            body: body,
            server: false
        });

        for (let i = 0; i < files.length; i++) {
            const file = files[i];
            await storeFile(fileKey(sessionId, file.name), file.data);
        }
    } catch (error) {
        console.error(error);
    }
}

export async function getFiles(sessionId) {
    const config = useRuntimeConfig();

    try {
        const res = await $fetch(`${config.public.apiUri}/files/${sessionId}`, {
            headers: authHeader(sessionId),
            server: false
        });

        const results = JSON.parse(res);

        if (results.success) {
            return results.response;
        }
    } catch (error) {
        console.error(error);
    }
    return [];
}

export async function deleteFile(filename, sessionId) {
    const config = useRuntimeConfig();

    try {
        await $fetch(`${config.public.apiUri}/files/${sessionId}/${encodeURIComponent(filename)}`, {
            method: 'DELETE',
            headers: authHeader(sessionId),
            server: false
        });
        await deleteEntry(fileKey(sessionId, filename));
    } catch (error) {
        console.error(error);
    }
}

/** IndexedDB key of an uploaded file. */
export function fileKey(sessionId, filename) {
    return `${sessionId}/${filename}`;
}