/** @type {import('tailwindcss').Config} */
export default {
  darkMode: "class",
  content: ["./index.html", "./src/**/*.{ts,tsx}"],
  theme: {
    extend: {
      fontFamily: {
        display: ['"Sora Variable"', "system-ui", "sans-serif"],
        sans: ['"Manrope Variable"', "system-ui", "sans-serif"],
      },
      colors: {
        void: "#0a0a10",
        neon: { DEFAULT: "#8b5cf6", soft: "#a78bfa", cyan: "#22d3ee" },
      },
      boxShadow: {
        glow: "0 0 0 1px rgba(139,92,246,.5), 0 8px 28px -6px rgba(139,92,246,.6)",
        glass: "0 12px 40px -14px rgba(0,0,0,.7)",
      },
      keyframes: {
        "fade-in": { from: { opacity: 0 }, to: { opacity: 1 } },
        "pop-in": {
          from: { opacity: 0, transform: "translate(-50%,-48%) scale(.97)" },
          to: { opacity: 1, transform: "translate(-50%,-50%) scale(1)" },
        },
      },
      animation: {
        "fade-in": "fade-in .18s ease-out",
        "pop-in": "pop-in .2s cubic-bezier(.2,.9,.3,1)",
      },
    },
  },
  plugins: [],
};
