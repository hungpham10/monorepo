/** @type {import('tailwindcss').Config} */
export default {
  content: ['./src/**/*.{astro,html,svelte,md,mdx,ts,tsx,js,jsx}'],
  theme: {
    extend: {
      screens: {
        mobile: '393px',
      },
      colors: {
        primary: '#1F2937',
        accent: '#00A52F',
        'accent-orange': '#E0830D',
        'accent-purple': '#9747FF',
        background: '#FFFFFF',
        text: '#111827',
        'text-secondary': '#4B5563',
        border: '#E5E7EB',
        // Figma "Lazy cat web app" (docs/design.json)
        ink: '#2A4659',
        cta: '#FBAB45',
        cream: '#FCF0DD',
        success: '#00A52F',
        muted: '#94A3B8',
      },
      fontFamily: {
        sans: ['Lato', 'system-ui', '-apple-system', 'BlinkMacSystemFont', 'Segoe UI', 'Roboto', 'Helvetica', 'Arial', 'sans-serif'],
        lato: ['Lato', 'system-ui', '-apple-system', 'BlinkMacSystemFont', 'Segoe UI', 'Roboto', 'Helvetica', 'Arial', 'sans-serif'],
        display: ['Inter', 'system-ui', '-apple-system', 'BlinkMacSystemFont', 'Segoe UI', 'Roboto', 'Helvetica', 'Arial', 'sans-serif'],
      },
    },
  },
  plugins: [],
};
