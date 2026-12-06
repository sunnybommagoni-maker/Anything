import { defineConfig, type Plugin } from "vitest/config";
import react from "@vitejs/plugin-react";

function singleFileBundlePlugin(): Plugin {
  return {
    name: "anything-singlefile-html",
    apply: "build",
    enforce: "post",
    generateBundle(_options, bundle) {
      const htmlAsset = bundle["index.html"];
      if (!htmlAsset || htmlAsset.type !== "asset") return;

      let html = typeof htmlAsset.source === "string"
        ? htmlAsset.source
        : new TextDecoder().decode(htmlAsset.source);

      let inlineCss = "";
      let inlineJs = "";

      for (const [fileName, entry] of Object.entries(bundle)) {
        if (entry.type === "asset" && fileName.endsWith(".css")) {
          const cssText = typeof entry.source === "string"
            ? entry.source
            : new TextDecoder().decode(entry.source);
          inlineCss += `${cssText}\n`;
          delete bundle[fileName];
        } else if (entry.type === "chunk" && fileName.endsWith(".js")) {
          inlineJs += `${entry.code}\n`;
          delete bundle[fileName];
        }
      }

      html = html
        .replace(/<script\b[^>]*type="module"[^>]*><\/script>\s*/gi, "")
        .replace(/<link\b[^>]*rel="stylesheet"[^>]*>\s*/gi, "")
        .replace(/href="\/(favicon\.[^"]+)"/g, 'href="./$1"');

      if (inlineCss) {
        const safeCss = inlineCss.replace(/<\/style/gi, "<\\/style");
        html = html.replace("</head>", () => `  <style>\n${safeCss}\n    </style>\n  </head>`);
      }
      if (inlineJs) {
        const safeJs = inlineJs.replace(/<\/script/gi, "<\\/script");
        html = html.replace("</body>", () => `  <script>\n${safeJs}\n    </script>\n  </body>`);
      }

      htmlAsset.source = html;
    },
  };
}

export default defineConfig({
  base: "./",
  plugins: [react(), singleFileBundlePlugin()],
  build: {
    cssCodeSplit: false,
    assetsInlineLimit: 100_000,
    rollupOptions: {
      output: {
        format: "iife",
        inlineDynamicImports: true,
      },
    },
  },
  test: {
    environment: "jsdom",
  },
});
