<template>
  <header class="relative z-20 border-b border-white/5 bg-slate-950/30 shrink-0">
    <div class="w-full max-w-[1600px] mx-auto px-4 lg:px-6 py-2 sm:py-2.5 flex items-center justify-between gap-3">
      <div class="flex items-center gap-2.5 min-w-0">
        <div class="w-8 h-8 rounded-lg bg-gradient-to-br from-blue-500 to-purple-600 flex items-center justify-center shadow-sm shadow-blue-500/20 shrink-0">
          <Cpu class="w-4 h-4 text-white" />
        </div>
        <div class="min-w-0">
          <h1 class="text-base font-bold text-white tracking-tight leading-tight">MachineID-Manage</h1>
          <p class="text-[11px] text-slate-400 leading-tight mt-0.5">
            Windows 机器码管理器 v{{ appVersion || '3.1.0' }}
          </p>
        </div>
      </div>
      <PermissionBadge class="shrink-0" />
    </div>
  </header>
</template>

<script setup lang="ts">
import { Cpu } from 'lucide-vue-next';
import { storeToRefs } from 'pinia';
import PermissionBadge from '@components/ui/PermissionBadge.vue';
import { useMachineIdStore } from '@stores';

const machineIdStore = useMachineIdStore();
const { appVersion } = storeToRefs(machineIdStore);
</script>
