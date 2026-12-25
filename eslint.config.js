import js from '@eslint/js';
import tsParser from '@typescript-eslint/parser';
import tsPlugin from '@typescript-eslint/eslint-plugin';
import vuePlugin from 'eslint-plugin-vue';
import vueParser from 'vue-eslint-parser';

const sharedRules = {
  ...js.configs.recommended.rules,
  // TypeScript already checks undefined identifiers and declares DOM types.
  'no-undef': 'off',
  'no-unused-vars': 'off',
  '@typescript-eslint/no-unused-vars': [
    'error',
    { argsIgnorePattern: '^_', varsIgnorePattern: '^_', caughtErrors: 'none' },
  ],
};

export default [
  {
    ignores: [
      'node_modules/**',
      'dist/**',
      'src-tauri/**',
      'target/**',
      'test-results/**',
      'coverage/**',
      'playwright-report/**',
      '.vitest/**',
    ],
  },
  {
    files: [
      'src/**/*.ts',
      'tests/**/*.ts',
      'e2e/**/*.ts',
      'vite.config.ts',
      'vitest.config.ts',
      'playwright.config.ts',
    ],
    languageOptions: {
      parser: tsParser,
      parserOptions: { ecmaVersion: 'latest', sourceType: 'module' },
    },
    plugins: { '@typescript-eslint': tsPlugin },
    rules: sharedRules,
  },
  {
    files: ['tests/security/**/*.ts'],
    rules: { 'no-regex-spaces': 'off' },
  },
  {
    files: ['src/**/*.vue'],
    languageOptions: {
      parser: vueParser,
      parserOptions: {
        parser: tsParser,
        ecmaVersion: 'latest',
        sourceType: 'module',
        extraFileExtensions: ['.vue'],
      },
    },
    plugins: { vue: vuePlugin, '@typescript-eslint': tsPlugin },
    rules: {
      ...sharedRules,
      'vue/no-unused-vars': 'error',
      'vue/multi-word-component-names': 'off',
    },
  },
];
