import type { Config } from "tailwindcss";

const config: Config = {
  content: [
    "./src/app/**/*.{js,ts,jsx,tsx,mdx}",
    "./src/components/**/*.{js,ts,jsx,tsx,mdx}",
    "./src/lib/**/*.{js,ts,jsx,tsx,mdx}",
  ],
  theme: {
    extend: {
      colors: {
        paper: "#F7F6F2",
        surface: "#FFFFFF",
        ink: "#0B0D10",
        "ink-muted": "#4B525B",
        "ink-subtle": "#6E7681",
        rule: "#D5D2CA",
        "rule-strong": "#0B0D10",
        crimson: "#7A1C3E",
        "crimson-deep": "#801818",
        "crimson-tint": "#F8EEF1",
        forest: "#14532D",
        "forest-tint": "#EDF5F0",
        amber: "#92400E",
        "amber-tint": "#FAF2E6",
      },
      fontFamily: {
        sans: [
          "Inter",
          "Helvetica Neue",
          "Helvetica",
          "Arial",
          "ui-sans-serif",
          "system-ui",
          "sans-serif",
        ],
        serif: [
          "Libre Baskerville",
          "Iowan Old Style",
          "Palatino Linotype",
          "Georgia",
          "serif",
        ],
        mono: [
          "IBM Plex Mono",
          "SFMono-Regular",
          "Menlo",
          "Monaco",
          "Consolas",
          "ui-monospace",
          "monospace",
        ],
      },
      borderRadius: {
        none: "0px",
        sm: "2px",
      },
    },
  },
  plugins: [],
};

export default config;
