/** @type {import('tailwindcss').Config} */

// Couleur à partir d'un triplet "r g b" défini en variable CSS (garde le support de l'opacité : bg-accent/20).
const rgb = (name) => `rgb(var(--${name}) / <alpha-value>)`;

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
        // Thème : toutes ces valeurs changent selon le mode (clair/sombre) et l'accent choisi. Voir src/index.css et src/lib/theme.tsx.
        void: rgb("bg"),
        surface: { DEFAULT: rgb("surface"), 2: rgb("surface-2") },
        ink: rgb("ink"), // blanc en sombre, encre en clair : pour bordures et voiles (border-ink/10)
        fg: { DEFAULT: rgb("fg"), soft: rgb("fg-soft"), muted: rgb("fg-muted"), faint: rgb("fg-faint") },
        well: { DEFAULT: "var(--well)", strong: "var(--well-strong)" },
        accent: { DEFAULT: rgb("accent"), soft: rgb("accent-soft"), 2: rgb("accent-2"), strong: rgb("accent-strong") },
      },
      boxShadow: {
        glow: "0 0 0 1px rgb(var(--accent) / .5), 0 8px 28px -6px rgb(var(--accent) / .55)",
        "glow-lg": "0 0 0 1px rgb(var(--accent) / .45), 0 18px 40px -16px rgb(var(--accent) / .5)",
        glass: "var(--shadow-glass)",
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
