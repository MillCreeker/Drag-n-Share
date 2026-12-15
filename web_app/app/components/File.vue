<template>
    <div>
        <div class="flex items-center justify-between py-2 px-4 rounded-lg shadow-md"
            :class="isOwner ? 'bg-stone-700' : 'bg-stone-800'">
            <div class="flex items-center">
                <i class="material-icons text-3xl">attach_file</i>
                <div class="ml-2 text-left">
                    <p class="text-lg">{{ filename }} ({{ convSize }})</p>
                    <p v-if="transferError" class="text-sm text-red-400">{{ transferError }}</p>
                </div>
            </div>
            <div v-if="isOwner" @click="_deleteFile">
                <i class="material-icons text-3xl text-red-500 cursor-pointer">close</i>
            </div>
            <div v-else>
                <div class="relative w-full bg-stone-600 rounded-lg h-2" >
                    <div :class="'absolute top-0 left-0 rounded-lg h-2 ' + (isFullyDownloaded ? 'bg-yellow-500' : 'bg-orange-500')"
                        :style="{ width: `${totalChunks ? (currChunk / totalChunks) * 100 : 0}%` }"></div>
                </div>
                <i class="material-icons text-3xl text-orange-500 cursor-pointer" @click="_downloadFile">download</i>
            </div>
        </div>
    </div>
</template>

<script setup>
import { onMounted } from 'vue';
import { deleteFile } from '~/utils/api';

const route = useRoute();

const { filename, size, isOwner, cbRefresh, cbDownload, totalChunks, currChunk, isFullyDownloaded, transferError } = defineProps(['filename', 'size', 'isOwner', 'cbRefresh', 'cbDownload', 'totalChunks', 'currChunk', 'isFullyDownloaded', 'transferError']);

let convSize = ref('');

const _deleteFile = async () => {
    const sessionId = route.params.sessionId;
    await deleteFile(filename, sessionId);
    cbRefresh();
};

const _downloadFile = async () => {
    await cbDownload(filename);
};

function convertSize(size) {
    const units = ['b', 'kb', 'mb', 'gb', 'tb'];
    let index = 0;
    let newSize = size;

    while (newSize >= 1000 && index < units.length - 1) {
        newSize /= 1000;
        index++;
    }

    return `${newSize.toFixed(1)} ${units[index]}`;
}

onMounted(() => {
    convSize.value = convertSize(size);
});
</script>
