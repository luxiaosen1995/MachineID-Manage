<template>
  <button
    :type="type"
    :disabled="disabled || loading"
    :class="buttonClasses"
    @click="$emit('click', $event)"
  >
    <Loader2 v-if="loading" class="w-3.5 h-3.5 animate-spin mr-1.5 shrink-0" />
    <slot />
  </button>
</template>

<script setup lang="ts">
import { computed } from 'vue';
import { Loader2 } from 'lucide-vue-next';
import { cva, type VariantProps } from 'class-variance-authority';
import { cn } from '@utils';

const buttonVariants = cva(
  'inline-flex items-center justify-center gap-1.5 whitespace-nowrap rounded-lg font-medium transition-colors duration-150 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-1 disabled:opacity-45 disabled:shadow-none disabled:cursor-not-allowed ring-offset-background select-none',
  {
    variants: {
      variant: {
        default:
          'bg-blue-600 text-white border border-blue-500/40 shadow-sm hover:bg-blue-500',
        destructive:
          'bg-red-600 text-white border border-red-500/40 shadow-sm hover:bg-red-500',
        outline:
          'border border-slate-600 bg-transparent hover:bg-slate-800 hover:border-slate-500 text-slate-200 hover:text-white',
        secondary:
          'bg-slate-800/90 text-slate-100 hover:bg-slate-700 border border-slate-600/80 hover:border-slate-500',
        ghost: 'hover:bg-slate-800 hover:text-white text-slate-300 border border-transparent',
        link: 'underline-offset-4 hover:underline text-blue-400 hover:text-blue-300',
      },
      size: {
        default: 'h-10 py-2 px-4 text-sm',
        sm: 'h-8 px-2.5 rounded-lg text-xs',
        lg: 'h-11 px-5 rounded-lg text-sm',
        icon: 'h-9 w-9',
      },
    },
    defaultVariants: {
      variant: 'default',
      size: 'default',
    },
  }
);

type ButtonVariantProps = VariantProps<typeof buttonVariants>;

interface Props {
  variant?: ButtonVariantProps['variant'];
  size?: ButtonVariantProps['size'];
  type?: 'button' | 'submit' | 'reset';
  disabled?: boolean;
  loading?: boolean;
  class?: string;
}

const props = withDefaults(defineProps<Props>(), {
  variant: 'default',
  size: 'default',
  type: 'button',
  disabled: false,
  loading: false,
});

defineEmits<{
  click: [event: MouseEvent];
}>();

const buttonClasses = computed(() => {
  return cn(buttonVariants({ variant: props.variant, size: props.size }), props.class);
});
</script>
