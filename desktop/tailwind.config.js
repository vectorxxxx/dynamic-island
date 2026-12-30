/** @type {import('tailwindcss').Config} */
// Theme extension derived from the Apple design system (see .agents/DESIGN_GUIDE.md).
export default {
  content: ["./index.html", "./src/**/*.{ts,tsx}"],
  theme: {
    extend: {
      colors: {
        ink: {
          black: "#000000",
          near: "#1d1d1f",
          gray: "#f5f5f7",
        },
        apple: {
          blue: "#0071e3",
          link: "#0066cc",
          bright: "#2997ff",
        },
        status: {
          green: "#30d158",
          amber: "#ffd60a",
          red: "#ff453b",
        },
        glass: {
          fill: "rgba(22, 22, 24, 0.72)",
          hair: "rgba(255, 255, 255, 0.10)",
        },
      },
      fontFamily: {
        display: [
          "Inter",
          "SF Pro Display",
          "Segoe UI Variable Display",
          "Segoe UI",
          "system-ui",
          "sans-serif",
        ],
        text: [
          "Inter",
          "SF Pro Text",
          "Segoe UI Variable Text",
          "Segoe UI",
          "system-ui",
          "sans-serif",
        ],
      },
      borderRadius: {
        pill: "980px",
        island: "26px",
      },
      boxShadow: {
        island:
          "0 10px 40px rgba(0, 0, 0, 0.45), 0 1px 0 rgba(255, 255, 255, 0.06) inset",
        card: "rgba(0, 0, 0, 0.22) 3px 5px 30px 0px",
      },
      letterSpacing: {
        tightish: "-0.374px",
      },
    },
  },
  plugins: [],
};
