import js from '@eslint/js'
import globals from 'globals'
import reactHooks from 'eslint-plugin-react-hooks'
import reactRefresh from 'eslint-plugin-react-refresh'
import tseslint from 'typescript-eslint'
import { defineConfig, globalIgnores } from 'eslint/config'
import noBareUiText from './eslint-rules/no-bare-ui-text.js'

export default defineConfig([
  // Native mobile toolchains copy third-party bridge bundles into generated
  // build directories. They are not application source and may contain rule
  // directives for plugins that GMED does not install.
  globalIgnores(['dist', 'android/**/build/**', 'ios/**/build/**']),
  {
    files: ['**/*.{ts,tsx}'],
    extends: [
      js.configs.recommended,
      tseslint.configs.recommended,
      reactHooks.configs.flat.recommended,
      reactRefresh.configs.vite,
    ],
    languageOptions: {
      ecmaVersion: 2020,
      globals: globals.browser,
    },
    rules: {
      'react-refresh/only-export-components': 'off',
      'react-hooks/exhaustive-deps': 'off',
      // React Compiler is enabled in vite.config.ts (babel-plugin-react-compiler).
      // Enforce purity, preserve-manual-memoization, and refs globally; legacy
      // ref-during-render debt (36 files) is ratcheted below, and
      // set-state-in-effect (285 legacy sites) is tracked separately.
      'react-hooks/preserve-manual-memoization': 'error',
      'react-hooks/purity': 'error',
      'react-hooks/refs': 'error',
      'react-hooks/set-state-in-effect': 'off',
    },
  },
  {
    // Legacy baseline for react-hooks/refs (36 files). Do NOT add new files here;
    // remove entries as these files are refactored.
    files: [
      'src/lib/use-appearance-theme.ts',
      'src/lib/use-unsaved-guard.ts',
      'src/pages/documents/ui/document-review-status.tsx',
      'src/pages/documents/ui/document-translation-dialog.tsx',
      'src/pages/documents/ui/floating-viewer/detached-document-host.tsx',
      'src/pages/documents/ui/floating-viewer/zoomable-image.tsx',
      'src/pages/invoices/page.tsx',
      'src/pages/leads/model/use-lead-payer-declaration.ts',
      'src/pages/leads/ui/lead-identity-document-data.tsx',
      'src/pages/leads/ui/lead-identity-recognition.tsx',
      'src/pages/leads/ui/lead-payer-paper-path.tsx',
      'src/pages/leads/ui/lead-payer-payment-route.tsx',
      'src/pages/leads/ui/lead-payer-section.tsx',
      'src/pages/leads/ui/lead-representative-details.tsx',
      'src/pages/medications/page.tsx',
      'src/pages/notes/page.tsx',
      'src/pages/orders/ui/order-appointment-entry.tsx',
      'src/pages/orders/ui/order-non-medical-appointment-dialog.tsx',
      'src/pages/orders/ui/order-plan-agreement.tsx',
      'src/pages/orders/ui/order-planning-workspace.tsx',
      'src/pages/orders/ui/order-visit-planner.tsx',
      'src/pages/patient-lead/lead-request-billing.tsx',
      'src/pages/patient-lead/lead-request-consent-form.tsx',
      'src/pages/patient-lead/lead-request-date-refusal.tsx',
      'src/pages/patient-lead/lead-request-disclosure-step.tsx',
      'src/pages/patient-lead/lead-request-follow-up.tsx',
      'src/pages/patient-lead/lead-request-invoice-recipient.tsx',
      'src/pages/patient-lead/lead-request-page.tsx',
      'src/pages/patient-lead/lead-request-parts.tsx',
      'src/pages/patient-lead/lead-request-payer-section.tsx',
      'src/pages/patient-lead/lead-request-representation.tsx',
      'src/pages/patient-lead/lead-request-server-sync.ts',
      'src/pages/patients/ui/sections/patient-documents-tab.tsx',
      'src/pages/payer-link/payer-link-form.tsx',
      'src/pages/payer-link/payer-link-page.tsx',
      'src/pages/payer-link/payer-link-parts.tsx',
    ],
    rules: {
      'react-hooks/refs': 'off',
    },
  },
  {
    // GMED works in German time only: every date and time is formatted in
    // Europe/Berlin, whatever time zone the browser runs in. Intl date
    // formatters and Date#toLocale(Date|Time)String default to the browser
    // zone, so they go through the app time-zone helpers instead.
    files: ['src/**/*.{ts,tsx}'],
    ignores: [
      'src/lib/app-time-zone.ts',
      'src/lib/intl-cache.ts',
      'src/**/*.test.{ts,tsx}',
    ],
    rules: {
      'no-restricted-properties': [
        'error',
        {
          object: 'Intl',
          property: 'DateTimeFormat',
          message:
            'Use appDateTimeFormat from @/lib/app-time-zone (German time, Europe/Berlin).',
        },
        {
          property: 'toLocaleDateString',
          message:
            'Use appDateTimeFormat(locale, options).format(date) from @/lib/app-time-zone (German time, Europe/Berlin).',
        },
        {
          property: 'toLocaleTimeString',
          message:
            'Use appDateTimeFormat(locale, options).format(date) from @/lib/app-time-zone (German time, Europe/Berlin).',
        },
      ],
    },
  },
  {
    // React Compiler caches what a component computes without reactive
    // inputs: uiText(key) and getLang() inside a component keep the old
    // language after a live RU/DE switch. Components pass `lang` from useLang().
    files: ['src/**/*.{ts,tsx}'],
    ignores: ['src/**/*.test.{ts,tsx}'],
    plugins: { gmed: { rules: { 'no-bare-ui-text': noBareUiText } } },
    rules: {
      'gmed/no-bare-ui-text': 'error',
    },
  },
  {
    // The stock dayjs adapter takes "today" from the browser's day; the date
    // pickers get theirs from AppAdapterDayjs. no-restricted-syntax rather than
    // no-restricted-imports, which the staff-navigation block below overrides.
    files: ['src/**/*.{ts,tsx}'],
    ignores: ['src/lib/app-date-adapter.ts', 'src/**/*.test.{ts,tsx}'],
    rules: {
      'no-restricted-syntax': [
        'error',
        {
          selector: "ImportDeclaration[source.value='@mui/x-date-pickers/AdapterDayjs']",
          message:
            'Use AppAdapterDayjs from @/lib/app-date-adapter: the date pickers mark the Berlin date as today.',
        },
        {
          selector: "JSXOpeningElement[name.name='select']",
          message:
            'No native <select>: use NativeComboboxSelect or SelectField from @/components/ui.',
        },
      ],
    },
  },
  {
    files: ['src/pages/**/*.tsx', 'src/components/**/*.tsx'],
    ignores: [
      'src/pages/login.tsx',
      'src/pages/patient-dashboard.tsx',
      'src/pages/patient-invoices.tsx',
      'src/pages/patient-appointments.tsx',
      'src/pages/patient-documents.tsx',
      'src/pages/patient-privacy.tsx',
      'src/pages/patient-services.tsx',
      'src/components/staff-link.tsx',
      'src/components/topbar.tsx',
      'src/components/nav-panel.tsx',
      'src/components/layout.tsx',
      'src/components/ui/**',
    ],
    rules: {
      'no-restricted-imports': [
        'error',
        {
          paths: [
            {
              name: 'react-router-dom',
              importNames: ['useNavigate'],
              message:
                'Use useStaffNavigate from @/lib/use-staff-navigate instead of useNavigate() for in-app staff navigation.',
            },
            {
              name: 'react-router-dom',
              importNames: ['Link'],
              message:
                'Use StaffLink from @/components/staff-link for in-app staff links (RBAC).',
            },
          ],
        },
      ],
    },
  },
])
