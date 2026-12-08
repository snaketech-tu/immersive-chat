// Strict, type-aware linting for the pages (src-ui). Generated bindings are left to ts-rs.
import js from '@eslint/js';
import sonarjs from 'eslint-plugin-sonarjs';
import tseslint from 'typescript-eslint';

export default tseslint.config(
  { ignores: ['ui/**', 'src-tauri/**', 'src-ui/bindings/**', 'node_modules/**', 'eslint.config.mjs'] },
  js.configs.recommended,
  tseslint.configs.strictTypeChecked,
  tseslint.configs.stylisticTypeChecked,
  sonarjs.configs.recommended,
  {
    languageOptions: { parserOptions: { projectService: true, tsconfigRootDir: import.meta.dirname } },
    rules: {
      '@typescript-eslint/switch-exhaustiveness-check': ['error', { considerDefaultExhaustiveForUnions: false, requireDefaultForNonUnion: true }],
      '@typescript-eslint/strict-boolean-expressions': ['error', { allowString: true, allowNumber: true, allowNullableObject: true }],
      '@typescript-eslint/explicit-function-return-type': ['error', { allowExpressions: true }],
      '@typescript-eslint/consistent-type-imports': 'error',
      '@typescript-eslint/no-non-null-assertion': 'error',
      // Async event handlers are the norm in the pages; their failures are reported where they matter.
      '@typescript-eslint/no-misused-promises': ['error', { checksVoidReturn: { arguments: false } }],
      // `void promise` marks a deliberately unawaited call, which no-floating-promises asks for.
      'sonarjs/void-use': 'off',
      // The type checker already counts arguments (and knows overloads and defaults).
      'sonarjs/no-extra-arguments': 'off',
      'sonarjs/no-nested-template-literals': 'off',
      'no-nested-ternary': 'off',
      'sonarjs/no-nested-conditional': 'off',
      complexity: ['error', 15],
      'max-depth': ['error', 3],
      'max-lines-per-function': ['error', { max: 60, skipBlankLines: true, skipComments: true }],
      'max-params': ['error', 4],
      eqeqeq: 'error',
    },
  },
);
