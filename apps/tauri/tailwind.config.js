/** @type {import('tailwindcss').Config} */
export default {
  darkMode: "class",
  content: [
    "./index.html",
    "./src/**/*.{vue,js,ts,jsx,tsx}",
  ],
  theme: {
    extend: {
      fontSize: {
        xs: ["var(--font-size-xs, 14px)", { lineHeight: "1.45" }],
        sm: ["var(--font-size-sm, 14px)", { lineHeight: "1.5" }],
        base: ["var(--font-size-base, 15px)", { lineHeight: "1.55" }],
        md: ["var(--font-size-md, 16px)", { lineHeight: "1.5" }],
        lg: ["var(--font-size-lg, 18px)", { lineHeight: "1.4" }],
        xl: ["var(--font-size-xl, 20px)", { lineHeight: "1.35" }],
        "2xl": ["var(--font-size-2xl, 24px)", { lineHeight: "1.3" }],
      },
      fontFamily: {
        sans: [
          '"Microsoft YaHei UI"',
          '"Microsoft YaHei"',
          '"PingFang SC"',
          '-apple-system',
          'BlinkMacSystemFont',
          '"Segoe UI"',
          'sans-serif',
        ],
      },
      colors: {
        primary: {
          DEFAULT: "var(--theme-primary)",
          hover: "var(--p-primary-hover-color)",
          active: "var(--p-primary-active-color)",
          light: "var(--theme-primary-light)",
          accent: "var(--theme-accent)",
          50: "var(--p-primary-50)",
          100: "var(--p-primary-100)",
          200: "var(--p-primary-200)",
          300: "var(--p-primary-300)",
          400: "var(--p-primary-400)",
          500: "var(--p-primary-500)",
          600: "var(--p-primary-600)",
          700: "var(--p-primary-700)",
          800: "var(--p-primary-800)",
          900: "var(--p-primary-900)",
          950: "var(--p-primary-950)",
        },
      },
      boxShadow: {
        "primary-sm": "0 2px 8px -1px var(--theme-primary-glow)",
        "primary-md": "0 4px 14px -2px var(--theme-primary-glow)",
      },
    },
  },
  plugins: [],
};
