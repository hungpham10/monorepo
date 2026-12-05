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
